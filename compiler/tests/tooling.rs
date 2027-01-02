//! The tools around the compiler: documentation comments and `uni doc`, and `uni test` and
//! `uni bench` with their options. Each test writes its programs to a folder of its own.

#[allow(dead_code)]
#[path = "../src/json.rs"]
mod json;

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use json::{obj, Json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A folder of files for one test, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str, files: &[(&str, &str)]) -> Scratch {
        let dir = std::env::temp_dir().join(format!("uni-tooling-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Scratch(dir)
    }

    fn path(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }

    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.path(p)).unwrap_or_else(|e| panic!("cannot read {}: {}", p, e))
    }

    /// `uni ARGS` run in the folder.
    fn uni(&self, args: &[&str], envs: &[(&str, &str)]) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
        c.args(args).current_dir(&self.0).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env_remove("FORCE_COLOR");
        for (k, v) in envs {
            c.env(k, v);
        }
        c.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

const SHAPES: &str = r#"//! Shapes on a plane.
//!
//! Every shape has an `area`; see [`Shape`](Shape).

/// A point.
pub struct Point {
    /// Across.
    pub x: f64
    /// Down.
    pub y: f64
    hidden: i64 = 0

    /// How far it is from the origin.
    pub fn norm(self): f64 {
        return self.x * self.x + self.y * self.y
    }
}

/// A shape, with its parts.
pub enum Shape {
    /// A circle around a `Point`.
    Circle(center: Point, radius: f64)
    /// A square.
    Square(side: f64)

    /// The shape's area, *roughly*.
    ///
    /// ```uni
    /// assert shapes.Shape.Square(2.0).area() == 4.0
    /// ```
    pub fn area(self): f64 {
        return match self {
            Circle(_, r) => 3.0 * r * r,
            Square(s) => s * s,
        }
    }
}

/// What can be drawn.
pub interface Drawable {
    /// Draws it.
    fn draw(self): String
}

/// The largest side.
pub const MAX_SIDE = 100

/// A list of shapes.
pub type Shapes = List<Shape>

/// Doubles a number.
///
/// - one
/// - two
///
/// ```uni
/// assert shapes.double(2) == 4
/// ```
pub fn double(n: i64): i64 {
    return n * 2
}

fn private_helper(): i64 {
    return 1
}
"#;

const MAIN: &str = r#"import shapes

/// Makes a `shapes.Point`.
pub fn origin(): shapes.Point {
    return shapes.Point { x: 0.0, y: 0.0 }
}

fn main() {
    print(shapes.double(origin().x as i64))
}
"#;

// ---------- documentation comments ----------

/// Doc comments are kept by `uni fmt`, which puts the comment and its declaration in the
/// canonical layout like any other code, and a file in that layout is left alone.
#[test]
fn doc_comments_survive_formatting() {
    let messy = "//! The module.\n//!\n//!   kept as written\n/// A point.\npub struct Point {\n    ///   Across.\n  pub x:f64\n}\n/// Twice.\n///\n/// ```uni\n/// assert m.twice(1) == 2\n/// ```\npub fn twice(n:i64):i64 {\n    return n*2\n}\n";
    let s = Scratch::new("fmt", &[("m.uni", messy), ("shapes.uni", SHAPES), ("main.uni", MAIN)]);
    let out = s.uni(&["fmt", "m.uni"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let want = "//! The module.\n//!\n//!   kept as written\n/// A point.\npub struct Point {\n    ///   Across.\n    pub x: f64\n}\n\n/// Twice.\n///\n/// ```uni\n/// assert m.twice(1) == 2\n/// ```\npub fn twice(n: i64): i64 {\n    return n * 2\n}\n";
    assert_eq!(s.read("m.uni"), want);
    let again = s.uni(&["fmt", "--check", "m.uni", "shapes.uni", "main.uni"], &[]);
    assert!(again.status.success(), "{}{}", text(&again.stdout), text(&again.stderr));
    // The comments change nothing about the program.
    let run = s.uni(&["run", "main.uni"], &[]);
    assert_eq!(text(&run.stdout), "0\n", "{}", text(&run.stderr));
}

/// `uni doc` writes a page per module with the public items, their signatures and their
/// comments as HTML, links between them, and a search index; every link leads somewhere.
#[test]
fn doc_pages() {
    let s = Scratch::new("doc", &[("shapes.uni", SHAPES), ("main.uni", MAIN)]);
    let out = s.uni(&["doc", ".", "-o", "site"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let page = s.read("site/shapes.html");
    for want in [
        "<h1>Module <code>shapes</code></h1>",
        "<p>Shapes on a plane.</p>",
        "<p>Every shape has an <code>area</code>; see <a href=\"shapes.html#enum.Shape\"><code>Shape</code></a>.</p>",
        "<section class=\"item\" id=\"struct.Point\">",
        "<span class=\"kw\">pub</span> <span class=\"kw\">struct</span> Point</code>",
        "id=\"Point.x\"",
        "<p>Across.</p>",
        "id=\"Point.norm\"",
        "id=\"Shape.Circle\"",
        "Circle(center: <a href=\"shapes.html#struct.Point\">Point</a>, radius: f64)",
        "<p>The shape&#39;s area".replace("&#39;", "'").as_str(),
        "<em>roughly</em>",
        "id=\"interface.Drawable\"",
        "id=\"Drawable.draw\"",
        "id=\"const.MAX_SIDE\"",
        "MAX_SIDE = 100",
        "id=\"type.Shapes\"",
        "<ul>\n<li>one</li>\n<li>two</li>\n</ul>",
        "<pre><code class=\"language-uni\"><span class=\"kw\">assert</span> shapes.double(<span class=\"nu\">2</span>) == <span class=\"nu\">4</span></code></pre>",
    ] {
        assert!(page.contains(want), "shapes.html lacks {:?}:\n{}", want, page);
    }
    // Private items and fields are left out.
    assert!(!page.contains("private_helper") && !page.contains("hidden"), "{}", page);
    let main = s.read("site/main.html");
    assert!(main.contains("<a href=\"shapes.html#struct.Point\">Point</a>"), "{}", main);
    let index = s.read("site/index.html");
    assert!(index.contains("<a href=\"shapes.html\"><code>shapes</code></a>") && index.contains("Shapes on a plane."), "{}", index);
    let search = json::parse(&s.read("site/search-index.json")).expect("the index is JSON");
    let names: Vec<&str> = search.items().iter().filter_map(|e| e.get("n").str()).collect();
    for want in ["shapes", "shapes.Point", "shapes.Point.norm", "shapes.Shape.Circle", "shapes.double", "main.origin"] {
        assert!(names.contains(&want), "{:?}", names);
    }
    assert!(s.read("site/search-index.js").starts_with("var UNI_SEARCH = ["));
    assert!(s.read("site/search.js").contains("UNI_SEARCH"));
    links_resolve(&s.path("site"));
}

/// Every `href` in the pages that is not a web address names a page that exists and, after
/// `#`, an `id` in it. Nothing is loaded from elsewhere.
fn links_resolve(dir: &Path) {
    let mut pages: HashMap<String, String> = HashMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "html") {
            pages.insert(p.file_name().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(&p).unwrap());
        }
    }
    let mut checked = 0;
    for (name, html) in &pages {
        assert!(!html.contains("src=\"http") && !html.contains("href=\"http://") && !html.contains("<link rel=\"stylesheet\" href=\"http"), "{} loads something from elsewhere", name);
        for part in html.split("href=\"").skip(1) {
            let target = &part[..part.find('"').unwrap()];
            if target.starts_with("http") || target.ends_with(".css") {
                continue;
            }
            let (file, anchor) = target.split_once('#').unwrap_or((target, ""));
            let file = if file.is_empty() { name.as_str() } else { file };
            let page = pages.get(file).unwrap_or_else(|| panic!("{} links to {}, which does not exist", name, target));
            if !anchor.is_empty() {
                assert!(page.contains(&format!("id=\"{}\"", anchor)), "{} links to {}, which has no such id", name, target);
            }
            checked += 1;
        }
    }
    assert!(checked > 10, "only {} links", checked);
}

/// `uni doc --std` documents the standard library: a page per module, every link resolving.
#[test]
fn doc_pages_for_the_standard_library() {
    let s = Scratch::new("docstd", &[]);
    std::fs::create_dir_all(&s.0).unwrap();
    let out = s.uni(&["doc", "--std", "-o", "std"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json_page = s.read("std/json.html");
    assert!(json_page.contains("id=\"fn.parse\"") && json_page.contains("id=\"Value.get\"") && json_page.contains("Reads JSON text."), "{}", json_page);
    let http = s.read("std/http.html");
    assert!(http.contains("<a href=\"http.html#struct.Request\">Request</a>"), "signatures link their types");
    links_resolve(&s.path("std"));
}

/// `uni doc --format json` writes the same items as one `docs.json`, for tools such as the
/// documentation site: each module with its items, signatures, comments and members.
#[test]
fn doc_json() {
    let s = Scratch::new("docjson", &[("shapes.uni", SHAPES), ("main.uni", MAIN)]);
    let out = s.uni(&["doc", ".", "-o", "site", "--format", "json"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let docs = json::parse(&s.read("site/docs.json")).expect("docs.json is JSON");
    let modules = docs.get("modules").items();
    let shapes = modules.iter().find(|m| m.get("name").str() == Some("shapes")).expect("a shapes module");
    assert_eq!(shapes.get("summary").str(), Some("Shapes on a plane."));
    let items = shapes.get("items").items();
    let point = items.iter().find(|i| i.get("name").str() == Some("Point")).expect("Point");
    assert_eq!(point.get("kind").str(), Some("struct"));
    assert_eq!(point.get("anchor").str(), Some("struct.Point"));
    let members: Vec<&str> = point.get("members").items().iter().filter_map(|m| m.get("name").str()).collect();
    assert!(members.contains(&"x") && members.contains(&"norm"), "{:?}", members);
    assert!(!items.iter().any(|i| i.get("name").str() == Some("private_helper")), "private items are left out");
    let out = s.uni(&["doc", ".", "--format", "yaml"], &[]);
    assert!(!out.status.success(), "an unknown format is an error");
}

/// The language server shows a declaration's `///` comment in hover and in completion.
#[test]
fn doc_comments_in_the_language_server() {
    struct Lsp {
        child: std::process::Child,
        stdin: std::process::ChildStdin,
        stdout: BufReader<std::process::ChildStdout>,
        next: i64,
    }
    impl Lsp {
        fn send(&mut self, m: Json) {
            let body = m.text();
            write!(self.stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
            self.stdin.flush().unwrap();
        }
        fn request(&mut self, method: &str, params: Json) -> Json {
            self.next += 1;
            let id = self.next;
            self.send(obj([("jsonrpc", "2.0".into()), ("id", id.into()), ("method", method.into()), ("params", params)]));
            loop {
                let mut n = 0;
                loop {
                    let mut line = String::new();
                    assert!(self.stdout.read_line(&mut line).unwrap() > 0, "the server stopped");
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        n = v.trim().parse().unwrap();
                    }
                }
                let mut buf = vec![0u8; n];
                self.stdout.read_exact(&mut buf).unwrap();
                let m = json::parse(std::str::from_utf8(&buf).unwrap()).unwrap();
                if m.get("id").int() == Some(id) {
                    return m.get("result").clone();
                }
            }
        }
    }
    impl Drop for Lsp {
        fn drop(&mut self) {
            let _ = self.child.kill();
        }
    }
    let s = Scratch::new("lsp", &[("shapes.uni", SHAPES), ("main.uni", MAIN)]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_uni")).arg("lsp").current_dir(&s.0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut c = Lsp { child, stdin, stdout, next: 0 };
    c.request("initialize", obj([("capabilities", obj([]))]));
    let uri = format!("file://{}", s.path("main.uni").canonicalize().unwrap().display());
    let doc = obj([("uri", uri.as_str().into())]);
    // Hover over `double` in `shapes.double(...)`.
    let line = MAIN.lines().position(|l| l.contains("shapes.double")).unwrap();
    let col = MAIN.lines().nth(line).unwrap().find("double").unwrap() + 1;
    let hover = c.request("textDocument/hover", obj([("textDocument", doc.clone()), ("position", obj([("line", line.into()), ("character", col.into())]))]));
    let value = hover.get("contents").get("value").str().unwrap_or("").to_string();
    assert!(value.contains("fn double(n: i64): i64") && value.contains("Doubles a number.") && value.contains("- one") && !value.contains("///"), "{:?}", hover);
    // Completion after `shapes.`, typed on a line of its own: each item with its comment.
    let typed = MAIN.replace("fn main() {\n", "fn main() {\n    shapes.\n");
    let open = obj([("uri", uri.as_str().into()), ("languageId", "uni".into()), ("version", 1i64.into()), ("text", typed.as_str().into())]);
    c.send(obj([("jsonrpc", "2.0".into()), ("method", "textDocument/didOpen".into()), ("params", obj([("textDocument", open)]))]));
    let line = typed.lines().position(|l| l == "    shapes.").unwrap();
    let items = c.request("textDocument/completion", obj([("textDocument", doc), ("position", obj([("line", line.into()), ("character", 11i64.into())]))]));
    let double = items.items().iter().find(|i| i.get("label").str() == Some("double")).unwrap_or_else(|| panic!("{:?}", items));
    assert_eq!(double.get("documentation").get("kind").str(), Some("markdown"));
    assert!(double.get("documentation").get("value").str().unwrap_or("").starts_with("Doubles a number."), "{:?}", double);
    let point = items.items().iter().find(|i| i.get("label").str() == Some("Point")).unwrap_or_else(|| panic!("{:?}", items));
    assert_eq!(point.get("documentation").get("value").str(), Some("A point."));
}

// ---------- doc tests ----------

/// The ```uni blocks of documentation comments run as tests: a block without `main` is a
/// test body, one with `main` a program; `ignore` skips one and `no_run` only builds it. A
/// failure names the file and the line in the comment.
#[test]
fn doc_tests_pass_and_fail() {
    let lib = r#"//! Numbers.
//!
//! ```uni
//! assert numbers.half(4) == 2
//! ```

/// Half of `n`.
///
/// ```uni
/// print(numbers.half(10))
/// assert numbers.half(3) == 2
/// ```
///
/// ```uni,ignore
/// this is not Uni
/// ```
///
/// ```uni,no_run
/// import numbers
///
/// fn main() {
///     while true {}
/// }
/// ```
///
/// ```uni
/// import numbers
///
/// fn main() {
///     print("half of 8 is {numbers.half(8)}")
/// }
/// ```
pub fn half(n: i64): i64 {
    return n / 2
}

test "plain" {
    assert half(2) == 1
}
"#;
    let s = Scratch::new("doctest", &[("numbers.uni", lib)]);
    let out = s.uni(&["test", "numbers.uni"], &[]);
    assert_eq!(
        text(&out.stdout),
        "ok      plain\nok      doc module (line 3)\n5\nFAILED  doc half (line 9)\nignored doc half (line 14)\nok      doc half (line 18)\nhalf of 8 is 4\nok      doc half (line 26)\n4 passed, 1 failed, 1 ignored\n"
    );
    let err = text(&out.stderr);
    assert!(err.contains("assertion failed: numbers.half(3) == 2") && err.contains("--> numbers.uni:11:"), "{}", err);
    assert_eq!(out.status.code(), Some(1));
    // A block that does not compile is reported at its line too.
    let broken = lib.replace("assert numbers.half(3) == 2", "assert numbers.halve(3) == 2");
    std::fs::write(s.path("numbers.uni"), broken).unwrap();
    let out = s.uni(&["test", "numbers.uni", "--filter", "doc"], &[]);
    let err = text(&out.stderr);
    assert!(err.contains("numbers.uni:11:") && err.contains("halve"), "{}", err);
    assert!(text(&out.stdout).contains("1 file did not build"), "{}", text(&out.stdout));
}

/// The examples in the standard library's comments all pass.
#[test]
fn standard_library_doc_tests() {
    let s = Scratch::new("stddoc", &[]);
    std::fs::create_dir_all(&s.0).unwrap();
    let out = s.uni(&["test", "--std"], &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, text(&out.stderr));
    assert!(stdout.contains("ok      doc module (line 3)") && stdout.contains("<std>/json.uni"), "{}", stdout);
}

/// A failed `assert` says which part of an `&&` was false and shows both sides of a comparison,
/// each worked out once and in order.
#[test]
fn failed_asserts_show_values() {
    let src = r#"struct P {
    x: i64
    name: String
}

enum Shape implements Display {
    Dot
    Line(n: i64)

    fn display(self): String {
        return match self {
            Dot => "a dot".copy()
            Line(n) => "a line of {n}"
        }
    }
}

fn count(mut n: i64): i64 {
    n += 1
    print("counted {n}")
    return n
}

test "number" {
    const a = 3
    assert a == 5
}

test "part" {
    const a = 3
    assert a == 3 && a > 5 && a < 1
}

test "call" {
    const s = "abc"
    assert s.len == 3 && s.contains("z")
}

test "text" {
    const s = "a\nb".copy()
    assert s == "a"
}

test "the same" {
    assert "x".copy() != "x"
}

test "values" {
    const m = Map<String, i64> {}
    assert m.get("x") == Some(3)
}

test "struct" {
    assert P { x: 1, name: "a" } == P { x: 2, name: "a" }
}

test "display" {
    assert Shape.Line(3) == Shape.Dot
}

test "list" {
    assert [1, 2, 3].iter().map((x) => x * 2).to_list() == [2, 4, 7]
}

test "once" {
    var n = 0
    assert count(mut n) >= count(mut n)
}

test "either" {
    const a = 1
    assert a == 2 || a == 3
}

test "locked" {
    const m = Mutex.new([1])
    assert m.lock().len == 2
}

test "long" {
    var a = "".copy()
    for i in 0..2000 {
        a.push("é{i},")
    }
    const b = "{a}end"
    assert a == b
}
"#;
    let s = Scratch::new("assertvalues", &[("t.uni", src)]);
    let out = s.uni(&["test", "t.uni", "--jobs", "1"], &[]);
    let err = text(&out.stderr);
    let shown: Vec<&str> = err.lines().filter(|l| !l.starts_with("  -->")).collect();
    assert_eq!(
        shown.join("\n"),
        r#"panic: assertion failed: a == 5
  left:  3
  right: 5
panic: assertion failed: a == 3 && a > 5 && a < 1
  false: a > 5
  left:  3
  right: 5
panic: assertion failed: s.len == 3 && s.contains("z")
  false: s.contains("z")
panic: assertion failed: s == "a"
  left:  "a\nb"
  right: "a"
panic: assertion failed: "x".copy() != "x"
  both:  "x"
panic: assertion failed: m.get("x") == Some(3)
  left:  None
  right: Some(3)
panic: assertion failed: P { x: 1, name: "a" } == P { x: 2, name: "a" }
  left:  P { x: 1, name: "a" }
  right: P { x: 2, name: "a" }
panic: assertion failed: Shape.Line(3) == Shape.Dot
  left:  a line of 3
  right: a dot
panic: assertion failed: [1, 2, 3].iter().map((x) => x * 2).to_list() == [2, 4, 7]
  left:  [2, 4, 6]
  right: [2, 4, 7]
panic: assertion failed: count(mut n) >= count(mut n)
  left:  1
  right: 2
panic: assertion failed: a == 2 || a == 3
panic: assertion failed: m.lock().len == 2
  left:  1
  right: 2
panic: assertion failed: a == b
  left:  …991,é1992,é1993,é1994,é1995,é1996,é1997,é1998,é1999,"
  right: …991,é1992,é1993,é1994,é1995,é1996,é1997,é1998,é1999,end""#
    );
    assert!(text(&out.stdout).contains("counted 1\ncounted 2\nFAILED  once"), "{}", text(&out.stdout));
}

// ---------- the test runner ----------

const SLOW: &str = r#"import time

test "first" {
    time.sleep_blocking(400)
    print("first done")
}

test "second" {
    time.sleep_blocking(10)
    print("second done")
}

test "third" {
    time.sleep_blocking(400)
}

test "fourth" {
    time.sleep_blocking(400)
}
"#;

/// Tests run at the same time with `--jobs`, and their results still come in the order they
/// are written, each test's output before its line.
#[test]
fn tests_run_in_parallel_in_a_stable_order() {
    let s = Scratch::new("jobs", &[("slow.uni", SLOW)]);
    // Built once first, so the times below are the tests'.
    let _ = s.uni(&["test", "slow.uni", "--filter", "second"], &[]);
    let want = "first done\nok      first\nsecond done\nok      second\nok      third\nok      fourth\n4 passed, 0 failed\n";
    let started = Instant::now();
    let out = s.uni(&["test", "slow.uni", "--jobs", "4"], &[]);
    let parallel = started.elapsed();
    assert_eq!(text(&out.stdout), want, "{}", text(&out.stderr));
    let started = Instant::now();
    let out = s.uni(&["test", "slow.uni", "-j", "1"], &[]);
    let serial = started.elapsed();
    assert_eq!(text(&out.stdout), want);
    assert!(serial >= Duration::from_millis(1200), "{:?}", serial);
    assert!(parallel < serial - Duration::from_millis(400), "--jobs 4 took {:?}, --jobs 1 {:?}", parallel, serial);
    let bad = s.uni(&["test", "slow.uni", "--jobs", "0"], &[]);
    assert_eq!(bad.status.code(), Some(2));
}

/// `@serial` tests run with no other test running.
#[test]
fn serial_tests_run_alone() {
    let mut src = String::from("import fs\nimport time\n\n@blocking\nfn alone(name: str): Result<void> {\n    assert !fs.exists(\"busy\")\n    fs.write_text(\"busy\", name)?\n    time.sleep_blocking(150)\n    fs.remove(\"busy\")?\n}\n\n@blocking\nfn together(): Result<void> {\n    time.sleep_blocking(100)\n    assert !fs.exists(\"busy\")\n}\n");
    for i in 0..3 {
        src.push_str(&format!("\n@serial\ntest \"alone {}\" {{\n    alone(\"{}\")?\n}}\n\ntest \"shared {}\" {{\n    together()?\n}}\n", i, i, i));
    }
    let s = Scratch::new("serial", &[("serial.uni", &src)]);
    let out = s.uni(&["test", "serial.uni", "--jobs", "4"], &[]);
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    assert!(text(&out.stdout).ends_with("6 passed, 0 failed\n"), "{}", text(&out.stdout));
    // An attribute a test cannot have.
    std::fs::write(s.path("serial.uni"), "@fast\ntest \"x\" {\n}\n").unwrap();
    let out = s.uni(&["check", "serial.uni"], &[]);
    assert!(text(&out.stderr).contains("error[E0006]: unknown attribute `@fast` on a test"), "{}", text(&out.stderr));
}

const HANGS: &str = r#"test "quick" {
    assert 1 + 1 == 2
}

test "forever" {
    var i = 0
    while true {
        i += 1
    }
}

@timeout(0.5)
test "limited" {
    var i = 0
    while true {
        i += 1
    }
}
"#;

/// A test that runs too long is stopped and reported as a failure with its name; the others
/// go on. `--timeout` sets a limit for every test and `@timeout(SECONDS)` one for a test.
#[test]
fn timeouts() {
    let s = Scratch::new("timeout", &[("hangs.uni", HANGS)]);
    let started = Instant::now();
    let out = s.uni(&["test", "hangs.uni", "--timeout", "1"], &[]);
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(text(&out.stdout), "ok      quick\nFAILED  forever\nFAILED  limited\n1 passed, 2 failed\n");
    let err = text(&out.stderr);
    assert!(err.contains("`forever` ran for more than 1s and was stopped") && err.contains("`limited` ran for more than 0.5s and was stopped"), "{}", err);
    let bad = s.uni(&["test", "hangs.uni", "--timeout", "soon"], &[]);
    assert_eq!(bad.status.code(), Some(2));
}

/// What a `@skip_waits` test can't do: its own time is all it can skip. Each stops there with a
/// message, and the test after it runs; a test without the mark may do all of it.
#[test]
fn skip_waits_stops_at_what_is_outside() {
    let body = r#"@experimental import watch
import net
import process
import time

@skip_waits
test "a thread" {
    const h = spawn(() => 1)
    print(h.wait())
}

@skip_waits
test "a program" {
    print(process.run_blocking("true", [])?)
}

@skip_waits
test "a listener" {
    const l = net.listen("127.0.0.1", 0)?
    print(l.port > 0)
}

@skip_waits
test "a connection" {
    const dial = () => net.connect("127.0.0.1", 9)
    print(dial().wait().is_error())
}

@skip_waits
test "a watch" {
    const w = watch.open(".")?
    w.close()
}

@skip_waits
test "for ever" {
    time.sleep_blocking(9_223_372_036_854_775_807)
}

@skip_waits
@timeout(20)
test "for ever, async" {
    const start = () => time.sleep(9_223_372_036_854_775_807)
    start().wait()
}

@skip_waits
test "an hour" {
    time.sleep_blocking(3_600_000)
}
"#;
    let s = Scratch::new("skip_waits", &[("marked.uni", body), ("plain.uni", &body.split("@skip_waits\ntest \"for ever\"").next().unwrap().replace("@skip_waits\n", ""))]);
    let started = Instant::now();
    let out = s.uni(&["test", "marked.uni"], &[]);
    let err = text(&out.stderr);
    assert_eq!(
        text(&out.stdout),
        "FAILED  a thread\nFAILED  a program\nFAILED  a listener\nFAILED  a connection\nFAILED  a watch\nFAILED  for ever\nFAILED  for ever, async\nok      an hour\n1 passed, 7 failed\n",
        "{}",
        err
    );
    assert!(started.elapsed() < Duration::from_secs(60));
    let why = ": its clock jumps ahead, and nothing outside the test would follow. Take `@skip_waits` off this test";
    let lines: Vec<String> = ["start a thread (`spawn`)", "start another program", "open a socket", "open a socket", "watch files"].iter().map(|w| format!("panic: a `@skip_waits` test can't {}{}", w, why)).chain((0..2).map(|_| "panic: a `@skip_waits` test can't skip to the end of a wait that has none".to_string())).collect();
    assert_eq!(err.lines().collect::<Vec<_>>(), lines);
    let out = s.uni(&["test", "plain.uni"], &[]);
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
}

/// The program `changed_reruns_what_an_edit_reaches` edits: a test for each way code can be
/// reached.
const REACHED: &str = r#"import parts

@skip_waits
test "a constant" {
    assert parts.limit() == 10
}

test "a default argument" {
    assert parts.greet("ada") == "hello ada"
}

test "a drop" {
    const seen = Channel<i64>.new()
    parts.use_guard(seen)
    assert seen.try_receive() == Some(1)
}

test "a closure" {
    assert parts.each([1, 2, 3]) == 12
}

test "a generic" {
    assert parts.largest([3, 9, 4]) == 9
    assert parts.largest(["b", "c", "a"]) == "c"
}

test "an interface method" {
    const shapes: List<Box<any parts.Shape>> = [Box.new(parts.Square { side: 3 }), Box.new(parts.Strip { long: 5 })]
    assert parts.total(shapes) == 14
}

test "a field's type" {
    assert parts.wrapped(200) == 200
}

test "an async function" {
    const start = () => parts.later(4)
    assert start().wait() == 5
}

test "an enum's order" {
    assert parts.Level.Low < parts.Level.High
}

test "nothing of parts" {
    const two = () => 1 + 1
    assert two() == 2
}
"#;

const PARTS: &str = r#"import time

const LIMIT = 10

pub fn limit(): i64 {
    return LIMIT
}

pub fn greet(name: str, word: str = "hello"): String {
    return "{word} {name}"
}

struct Guard {
    seen: Channel<i64>

    fn drop(mut self) {
        self.seen.send(1)
    }
}

pub fn use_guard(seen: Channel<i64>) {
    const g = Guard { seen: seen }
    _ = g.seen
}

pub fn each(xs: [i64]): i64 {
    return xs.iter().map((x) => x * 2).sum()
}

pub fn largest<T: Ord>(xs: [T]): &T {
    var best = 0
    for i in 1..xs.len {
        if xs[i] > xs[best] { best = i }
    }
    return xs[best]
}

pub interface Shape {
    fn area(self): i64
}

pub struct Square implements Shape {
    pub side: i64

    fn area(self): i64 { return self.side * self.side }
}

pub struct Strip implements Shape {
    pub long: i64

    fn area(self): i64 { return self.long }
}

pub fn total(shapes: [Box<any Shape>]): i64 {
    var sum = 0
    for s in shapes { sum += s.area() }
    return sum
}

struct Small {
    n: u8
}

pub fn wrapped(n: i64): i64 {
    const s = Small { n: n as u8 }
    return s.n as i64
}

pub async fn later(n: i64): i64 {
    await time.sleep(1)
    return n + 1
}

pub enum Level implements Ord {
    Low
    High
}
"#;

/// `uni test --changed`: a bug planted in each kind of code runs the test that reaches it, which
/// fails, and no other; an edit that changes no code runs none.
#[test]
fn changed_reruns_what_an_edit_reaches() {
    let s = Scratch::new("changed", &[("main.uni", REACHED), ("parts.uni", PARTS)]);
    // A cache of its own: the one the other tests share remembers what passed in an earlier run.
    let cache = s.path("cache").display().to_string();
    let run = |args: &[&str]| {
        let out = s.uni(&[&["test", "main.uni"], args].concat(), &[("UNI_CACHE_DIR", &cache)]);
        (text(&out.stdout), text(&out.stderr))
    };
    let n = REACHED.matches("\ntest \"").count();
    let (out, err) = run(&["--changed"]);
    assert!(out.ends_with(&format!("{} passed, 0 failed, 0 unchanged\n", n)), "{}{}", out, err);
    let none = format!("0 passed, 0 failed, {} unchanged\n", n);
    assert_eq!(run(&["--changed"]).0, none);

    // No code changes: comments, lines that move, other names for locals of a function.
    std::fs::write(s.path("parts.uni"), format!("// Parts.\n\n{}", PARTS.replace("    var best = 0\n", "    // The first, so far.\n    var best = 0\n"))).unwrap();
    std::fs::write(s.path("main.uni"), format!("//! Tests.\n\n{}", REACHED)).unwrap();
    assert_eq!(run(&["--changed"]).0, none);
    std::fs::write(s.path("main.uni"), REACHED).unwrap();

    for (test, from, to) in [
        ("a constant", "LIMIT = 10", "LIMIT = 11"),
        ("a default argument", "word: str = \"hello\"", "word: str = \"hallo\""),
        ("a drop", "self.seen.send(1)", "self.seen.send(2)"),
        ("a closure", "(x) => x * 2", "(x) => x * 3"),
        ("a generic", "xs[i] > xs[best]", "xs[i] < xs[best]"),
        ("an interface method", "return self.long }", "return self.long + 1 }"),
        ("a field's type", "    n: u8\n}\n\npub fn wrapped(n: i64): i64 {\n    const s = Small { n: n as u8 }", "    n: i8\n}\n\npub fn wrapped(n: i64): i64 {\n    const s = Small { n: n as i8 }"),
        ("an async function", "return n + 1", "return n + 2"),
        ("an enum's order", "    Low\n    High\n", "    High\n    Low\n"),
    ] {
        assert_eq!(PARTS.matches(from).count(), 1, "{}", test);
        std::fs::write(s.path("parts.uni"), PARTS.replace(from, to)).unwrap();
        let want = format!("FAILED  {}\n0 passed, 1 failed, {} unchanged\n", test, n - 1);
        // A failure is never kept, so it runs again though nothing changed since.
        for _ in 0..2 {
            let (out, err) = run(&["--changed"]);
            assert_eq!(out, want, "{}: {}", test, err);
        }
        // All of them, for the same answer.
        let (out, _) = run(&[]);
        assert!(out.contains(&format!("FAILED  {}\n", test)) && out.ends_with(&format!("{} passed, 1 failed\n", n - 1)), "{}: {}", test, out);
        std::fs::write(s.path("parts.uni"), PARTS).unwrap();
        assert_eq!(run(&["--changed"]).0, none, "{}: as it was", test);
    }

    // The tests themselves: one that changed, one put before the others, and how one is run.
    let (out, _) = {
        let first = REACHED.replacen("@skip_waits\n", "test \"new\" {\n    assert true\n}\n\n@skip_waits\n", 1);
        std::fs::write(s.path("main.uni"), first.replace("assert two() == 2", "assert two() == 3")).unwrap();
        run(&["--changed"])
    };
    assert_eq!(out, format!("ok      new\nFAILED  nothing of parts\n1 passed, 1 failed, {} unchanged\n", n - 1));
    std::fs::write(s.path("main.uni"), REACHED.replace("@skip_waits\n", "@timeout(9)\n")).unwrap();
    assert_eq!(run(&["--changed"]).0, format!("ok      a constant\n1 passed, 0 failed, {} unchanged\n", n - 1));
}

/// What `--changed` says of tests that use more than their code, what a run without it keeps, and
/// what it doesn't go with.
#[test]
fn changed_and_the_world_outside() {
    let src = r#"import date
import fs
import os
import process
import time

test "pure" {
    time.sleep_blocking(1)
    assert 1 + 1 == 2
}

test "a file" {
    assert fs.read_text("answer")? == "42"
}

test "the clock" {
    assert date.unix_ms() > 0
}

test "a variable" {
    assert os.env("NO_SUCH_VARIABLE") == None
}

test "a program" {
    assert process.run_blocking("true", [])? == 0
}
"#;
    let s = Scratch::new("outside", &[("a.uni", src), ("b.uni", "/// ```uni\n/// assert b.two() == 2\n/// ```\npub fn two(): i64 {\n    return 2\n}\n"), ("answer", "42")]);
    let cache = s.path("cache").display().to_string();
    let uni = |args: &[&str], env: &[(&str, &str)]| s.uni(&[&["test"], args].concat(), &[&[("UNI_CACHE_DIR", cache.as_str())], env].concat());
    let last = |args: &[&str]| {
        let out = text(&uni(args, &[]).stdout);
        out.lines().last().unwrap_or_default().to_string()
    };
    // A run without the option keeps what passed too.
    assert_eq!(last(&["."]), "6 passed, 0 failed (in 2 files)");
    assert_eq!(last(&[".", "--changed"]), "0 passed, 0 failed, 6 unchanged (4 of them use files, the clock or other programs) (in 2 files)");
    assert_eq!(last(&["b.uni", "--changed"]), "0 passed, 0 failed, 1 unchanged");
    // What it can't see: a file that changed. A run of everything does, and takes the pass back.
    std::fs::write(s.path("answer"), "41").unwrap();
    assert_eq!(last(&["a.uni", "--changed"]), "0 passed, 0 failed, 5 unchanged (4 of them use files, the clock or other programs)");
    assert_eq!(last(&["a.uni"]), "4 passed, 1 failed");
    assert_eq!(last(&["a.uni", "--changed"]), "0 passed, 1 failed, 4 unchanged (3 of them use files, the clock or other programs)");
    std::fs::write(s.path("answer"), "42").unwrap();
    // Only what is printed has its file's name over it.
    let out = uni(&[".", "--changed"], &[]);
    assert_eq!(text(&out.stdout), "a.uni\nok      a file\n1 passed, 0 failed, 5 unchanged (3 of them use files, the clock or other programs) (in 2 files)\n");

    let out = text(&uni(&["a.uni", "--changed", "--filter", "pure", "--format", "json"], &[]).stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains("\"name\":\"pure\",\"result\":\"unchanged\""), "{}", out);
    assert!(lines[1].contains("\"passed\":0,\"failed\":0,\"ignored\":0,\"skipped\":0,\"unchanged\":1,\"unchanged_outside\":0"), "{}", out);
    assert!(text(&uni(&["a.uni", "--changed", "--format", "junit"], &[]).stdout).contains("skipped=\"5\""));

    for (args, env, why) in [
        (&["--coverage"][..], &[][..], "does not go with `--coverage`"),
        (&["--list"], &[], "does not go with `--list`"),
        (&[], &[("UNI_NO_CACHE", "1")], "needs the build cache"),
    ] {
        let out = uni(&[&["a.uni", "--changed"], args].concat(), env);
        assert_eq!(out.status.code(), Some(2));
        assert!(text(&out.stderr).contains(why), "{}", text(&out.stderr));
    }
}

/// A test that can't check what it is for here is shown as skipped, with why, and never counted
/// as passed: one for other systems, by `@target` or its file's name, and one that calls
/// `testing.skip`. The others in the file still run under their own names. §20/skipped
/// §20/skip-call
#[test]
fn skipped_tests() {
    let away = if cfg!(target_os = "macos") { "linux" } else { "macos" };
    let main = r#"@experimental import testing
import os

fn need(name: str) {
    if os.env(name) == None {
        testing.skip("{name} isn't\n  set")
    }
}

@target(AWAY)
test "elsewhere" {
    assert there() == 1
}

@target(AWAY)
fn there(): i64 {
    return 1
}

test "wrong" {
    assert 1 == 2
}

test "needs a service" {
    print("looking")
    need("UNI_TEST_NO_SUCH_SERVICE")
    assert 1 == 2
}

@target(unix)
test "here" {
    const path = os.env("PATH") ?? testing.skip("no PATH")
    assert path.len > 0
}

@target(AWAY)
@serial
test "elsewhere too" {
    assert false
}

test "last" {
    assert 3 == 4
}
"#
    .replace("AWAY", away);
    let s = Scratch::new("skipped", &[("a.uni", &main), (&format!("b.{}.uni", away), "import no_such_module\n\ntest \"another file\" {\n    assert no_such_module.x()\n}\n")]);
    let uni = |args: &[&str], env: &[(&str, &str)]| s.uni(&[&["test"], args].concat(), env);

    let out = uni(&["a.uni"], &[]);
    let want = format!("skipped elsewhere: only for {away}\nFAILED  wrong\nlooking\nskipped needs a service: UNI_TEST_NO_SUCH_SERVICE isn't set\nok      here\nskipped elsewhere too: only for {away}\nFAILED  last\n1 passed, 2 failed, 3 skipped\n");
    assert_eq!(text(&out.stdout), want, "{}", text(&out.stderr));
    assert_eq!(out.status.code(), Some(1));
    // It runs when what it needs is there, and a skipped one is not kept as passed.
    let out = uni(&["a.uni", "--filter", "needs", "--changed"], &[]);
    assert!(text(&out.stdout).ends_with("0 passed, 0 failed, 1 skipped, 0 unchanged\n"), "{}", text(&out.stdout));
    assert_eq!(out.status.code(), Some(0));
    let out = uni(&["a.uni", "--filter", "needs", "--changed"], &[("UNI_TEST_NO_SUCH_SERVICE", "1")]);
    assert_eq!(text(&out.stdout), "looking\nFAILED  needs a service\n0 passed, 1 failed, 0 unchanged\n");
    // A file for other systems is not built.
    let out = uni(&[".", "--filter", "another"], &[]);
    assert_eq!(text(&out.stdout), format!("b.{away}.uni\nskipped another file: only for {away}\n0 passed, 0 failed, 1 skipped (in 1 file)\n"), "{}", text(&out.stderr));

    let out = uni(&["a.uni", "--format", "json", "--filter", "e"], &[]);
    let lines: Vec<Json> = text(&out.stdout).lines().map(|l| json::parse(l).unwrap_or_else(|| panic!("not JSON: {}", l))).collect();
    assert_eq!((lines[0].get("result").str(), lines[0].get("why").str()), (Some("skipped"), Some(format!("only for {away}").as_str())));
    assert_eq!(lines.last().unwrap().get("skipped").int(), Some(3));
    let xml = text(&uni(&["a.uni", "--format", "junit"], &[]).stdout);
    assert!(xml.contains("skipped=\"3\"") && xml.contains("<skipped message=\"UNI_TEST_NO_SUCH_SERVICE isn't set\"/>"), "{}", xml);

    // Outside a test there is nothing to skip.
    std::fs::write(s.path("run.uni"), "@experimental import testing\n\nfn main() {\n    testing.skip(\"x\")\n}\n").unwrap();
    let out = s.uni(&["run", "run.uni"], &[]);
    assert_eq!(out.status.code(), Some(101));
    assert!(text(&out.stderr).contains("`testing.skip` was called outside a test"), "{}", text(&out.stderr));
}

const MIXED: &str = r#"test "adds" {
    assert 1 + 1 == 2
}

test "fails <here>" {
    print("about to fail")
    assert 1 + 1 == 3
}

test "after" {
    assert true
}
"#;

/// `--format json` writes one object per test and a summary; `--format junit` writes JUnit
/// XML; `--list` names the tests without building anything; `--fail-fast` stops at the
/// first failure.
#[test]
fn machine_readable_output_list_and_fail_fast() {
    let s = Scratch::new("formats", &[("mixed.uni", MIXED), ("other.uni", "test \"other\" {\n    assert true\n}\n")]);
    let out = s.uni(&["test", "mixed.uni", "--format", "json"], &[]);
    let lines: Vec<Json> = text(&out.stdout).lines().map(|l| json::parse(l).unwrap_or_else(|| panic!("not JSON: {}", l))).collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].get("type").str(), Some("test"));
    assert_eq!(lines[0].get("name").str(), Some("adds"));
    assert_eq!(lines[0].get("result").str(), Some("ok"));
    assert_eq!(lines[0].get("file").str(), Some("mixed.uni"));
    assert_eq!(lines[1].get("result").str(), Some("failed"));
    assert_eq!(lines[1].get("stdout").str(), Some("about to fail\n"));
    assert!(lines[1].get("stderr").str().unwrap().contains("assertion failed: 1 + 1 == 3"));
    assert!(matches!(lines[1].get("duration_ms"), Json::Num(_)));
    assert_eq!(lines[3].get("type").str(), Some("summary"));
    assert_eq!(lines[3].get("passed").int(), Some(2));
    assert_eq!(lines[3].get("failed").int(), Some(1));

    let out = s.uni(&["test", ".", "--format", "junit"], &[]);
    let xml = text(&out.stdout);
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"uni test\" tests=\"4\" failures=\"1\""), "{}", xml);
    assert!(xml.contains("<testsuite name=\"mixed.uni\" tests=\"3\" failures=\"1\" skipped=\"0\""), "{}", xml);
    assert!(xml.contains("<testcase name=\"fails &lt;here&gt;\" classname=\"mixed.uni\""), "{}", xml);
    assert!(xml.contains("<failure message=\"failed\">panic: assertion failed: 1 + 1 == 3"), "{}", xml);
    assert!(xml.contains("<system-out>about to fail\n</system-out>"), "{}", xml);
    assert!(xml.contains("<testsuite name=\"other.uni\" tests=\"1\" failures=\"0\""), "{}", xml);
    assert!(xml.trim_end().ends_with("</testsuites>"));

    let started = Instant::now();
    let out = s.uni(&["test", ".", "--list"], &[("UNI_CACHE_DIR", "/nonexistent/cache")]);
    assert_eq!(text(&out.stdout), "mixed.uni: adds\nmixed.uni: fails <here>\nmixed.uni: after\nother.uni: other\n");
    assert!(started.elapsed() < Duration::from_secs(5));
    let out = s.uni(&["test", "mixed.uni", "--list", "--filter", "a"], &[]);
    assert_eq!(text(&out.stdout), "adds\nfails <here>\nafter\n");

    let out = s.uni(&["test", ".", "--fail-fast", "--jobs", "1"], &[]);
    assert_eq!(text(&out.stdout), "mixed.uni\nok      adds\nabout to fail\nFAILED  fails <here>\n1 passed, 1 failed (in 1 file)\n");
    assert_eq!(out.status.code(), Some(1));
}

/// `--coverage` counts the lines the tests ran, through gcc's coverage and gcov, prints a
/// line per file and writes lcov. Skipped where the toolchain has no coverage.
#[test]
fn coverage() {
    let lib = "pub fn sign(n: i64): i64 {\n    if n < 0 {\n        return -1\n    }\n    if n == 0 {\n        return 0\n    }\n    return 1\n}\n";
    let tests = "import lib\n\ntest \"signs\" {\n    assert lib.sign(5) == 1\n    assert lib.sign(-5) == -1\n}\n";
    let s = Scratch::new("coverage", &[("lib.uni", lib), ("lib_test.uni", tests)]);
    let out = s.uni(&["test", "lib_test.uni", "--coverage", "--coverage-out", "cov.lcov"], &[]);
    if out.status.code() == Some(2) && text(&out.stderr).contains("--coverage` needs") {
        skipped!("{}", text(&out.stderr).trim());
        return;
    }
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, text(&out.stderr));
    assert!(stdout.contains("coverage\n") && stdout.contains("lib.uni ") && stdout.contains("80.0%  4/5 lines"), "{}{}", stdout, text(&out.stderr));
    let lcov = s.read("cov.lcov");
    let lib_record = lcov.split("end_of_record").find(|r| r.contains("SF:lib.uni")).unwrap_or_else(|| panic!("{}", lcov));
    for want in ["DA:2,2", "DA:3,1", "DA:5,1", "DA:6,0", "DA:8,1", "LF:5", "LH:4"] {
        assert!(lib_record.contains(want), "{} lacks {}", lib_record, want);
    }
    // A missing gcov is a clear error.
    let out = s.uni(&["test", "lib_test.uni", "--coverage"], &[("UNI_GCOV", "no-such-gcov")]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("`no-such-gcov` is not installed"), "{}", text(&out.stderr));
}

// ---------- benchmarks ----------

/// `uni bench` times each `@bench` function in a release build: the median time per call,
/// with its spread. `bench.keep` keeps the work from being optimized away.
#[test]
fn benchmarks() {
    let src = r#"import bench

fn sum_to(n: i64): i64 {
    var t = 0
    for i in 0..n {
        t += i
    }
    return t
}

@bench
fn sum_small() {
    _ = bench.keep(sum_to(bench.keep(1000)))
}

@bench
fn fill_large() {
    var xs = List<i64>.new()
    for i in 0..bench.keep(100000) {
        xs.push(i)
    }
    _ = bench.keep(xs.len)
}

test "sums" {
    assert sum_to(4) == 6
}
"#;
    let s = Scratch::new("bench", &[("sums.uni", src)]);
    let out = s.uni(&["bench", "sums.uni"], &[("UNI_BENCH_MS", "100")]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, text(&out.stderr));
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines[0], "sums.uni");
    assert!(lines[1].starts_with("bench   sum_small") && lines[1].contains("/call  ± "), "{}", stdout);
    assert!(lines[2].starts_with("bench   fill_large"), "{}", stdout);
    assert_eq!(lines[3], "2 benchmarks in 1 file");
    let out = s.uni(&["bench", "sums.uni", "--format", "json", "--filter", "fill"], &[("UNI_BENCH_MS", "100")]);
    let rows: Vec<Json> = text(&out.stdout).lines().map(|l| json::parse(l).unwrap()).collect();
    assert_eq!(rows.len(), 2, "{}{}", text(&out.stdout), text(&out.stderr));
    assert_eq!(rows[0].get("name").str(), Some("fill_large"));
    let num = |k: &str| match rows[0].get(k) {
        Json::Num(n) => *n,
        other => panic!("{}: {:?}", k, other),
    };
    // Filling a list of 100000 numbers takes more than a microsecond.
    assert!(num("median_ns") > 1000.0 && num("min_ns") <= num("median_ns") && num("median_ns") <= num("max_ns") && num("samples") >= 5.0, "{:?}", rows[0]);
    // The tests are still tests.
    let t = s.uni(&["test", "sums.uni"], &[]);
    assert_eq!(text(&t.stdout), "ok      sums\n1 passed, 0 failed\n");
    // A benchmark takes no arguments and returns nothing.
    std::fs::write(s.path("sums.uni"), "@bench\nfn bad(n: i64): i64 {\n    return n\n}\n").unwrap();
    let out = s.uni(&["check", "sums.uni"], &[]);
    assert!(text(&out.stderr).contains("error[E0006]: `@bench` is for a function with no parameters that returns nothing"), "{}", text(&out.stderr));
}

/// `uni check` on a folder checks the tests of every file, also of files a program read
/// before, and says what is wrong once, in the order of the files. A mistake in one file's
/// tests hides nothing of the others.
#[test]
fn check_a_folder_with_tests() {
    let good = "test \"adds\" {\n    assert add(1, 2) == 3\n}\n";
    let s = Scratch::new(
        "check-folder",
        &[
            ("main.uni", "import a\nimport z\n\nfn main() {\n    print(\"{a.add(1, 2)} {z.twice(2)}\")\n}\n"),
            ("a.uni", &format!("pub fn add(x: i64, y: i64): i64 {{\n    return x + y\n}}\n\n{}", good)),
            ("z.uni", "import a\n\npub fn twice(x: i64): i64 {\n    return a.add(x, x)\n}\n\ntest \"twice\" {\n    assert twice(2) == 4\n}\n"),
            ("lonely.uni", "import a\n\ntest \"lonely\" {\n    assert a.add(1, 1) == 2\n}\n"),
        ],
    );
    let check = || {
        let out = s.uni(&["check", ".", "--json"], &[]);
        let found: Vec<(String, String)> = text(&out.stdout)
            .lines()
            .map(|l| {
                let d = json::parse(l).unwrap();
                (d.get("file").str().unwrap().trim_start_matches("./").to_string(), d.get("message").str().unwrap().to_string())
            })
            .collect();
        (out.status.success(), found)
    };
    assert_eq!(check(), (true, vec![]));
    // Mistakes in the tests of two files the program reads, and in one it does not.
    let add = |file: &str, more: &str| std::fs::write(s.path(file), s.read(file) + more).unwrap();
    add("z.uni", "\ntest \"wrong\" {\n    assert twice(\"z\") == 4\n}\n");
    add("a.uni", "\ntest \"wrong\" {\n    assert add(1, \"a\") == 4\n}\n");
    add("lonely.uni", "\ntest \"wrong\" {\n    assert a.add(1, true) == 4\n}\n");
    let (ok, found) = check();
    assert!(!ok);
    let files: Vec<&str> = found.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(files, ["a.uni", "lonely.uni", "z.uni"], "{:?}", found);
    // One outside the tests is said once, though three programs read the file.
    add("a.uni", "\npub fn half(x: i64): i64 {\n    return \"x\"\n}\n");
    let (_, found) = check();
    let files: Vec<&str> = found.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(files, ["a.uni", "a.uni", "lonely.uni", "z.uni"], "{:?}", found);
}

/// `uni check --target SYSTEM` checks a program as it is for another system, and
/// `--all-targets` for every system, saying each error once, under the first system it is
/// found for. §12.2/target-system
#[test]
fn check_for_other_systems() {
    let s = Scratch::new(
        "targets",
        &[(
            "main.uni",
            "@target(macos)\nfn only_mac(): i64 {\n    return 1\n}\n\n@target(windows)\nfn only_windows(): i64 {\n    return 2\n}\n\n@target(macos)\nfn main() {\n    print(only_mac())\n}\n\n@target(else)\nfn main() {\n    print(only_windows())\n}\n",
        )],
    );
    let out = s.uni(&["check", "main.uni", "--target", "macos"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = s.uni(&["check", "main.uni", "--target", "aarch64-linux-android"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("`only_windows` is declared only for windows"), "{}", text(&out.stderr));
    // Windows is fine; Linux, iOS and Android are not, with the same error, said once under
    // the first of them.
    let out = s.uni(&["check", "main.uni", "--all-targets"], &[]);
    assert_eq!(out.status.code(), Some(1));
    let err = text(&out.stderr);
    assert_eq!(err.matches("is declared only for windows").count(), 1, "{}", err);
    assert!(err.starts_with("for linux:"), "{}", err);
    let out = s.uni(&["check", "main.uni", "--target", "beos"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("`beos` is not a system"), "{}", text(&out.stderr));
    let out = s.uni(&["check", "main.uni", "--target", "macos", "--all-targets"], &[]);
    assert_eq!(out.status.code(), Some(2));
}

/// A module's files for some systems, by their names. §12.2/target-files
/// §12.2/target-file-errors
#[test]
fn files_for_some_systems() {
    // `import notify` takes notify.linux.uni on Linux, notify.apple.uni on macOS and iOS, and
    // notify.uni elsewhere. The Windows file lacks `hello`, which only `--all-targets` and
    // `--target windows` see.
    let s = Scratch::new(
        "target-files",
        &[
            ("main.uni", "import notify\n\nfn main() {\n    print(notify.hello())\n}\n"),
            ("notify.uni", "pub fn hello(): String {\n    return \"anywhere\"\n}\n"),
            ("notify.linux.uni", "pub fn hello(): String {\n    return \"linux\"\n}\n"),
            ("notify.apple.uni", "pub fn hello(): String {\n    return \"apple\"\n}\n"),
            ("notify.windows.uni", "pub fn goodbye(): String {\n    return \"windows\"\n}\n"),
            ("alone.uni", "import only\n\nfn main() {\n    print(only.it())\n}\n"),
            ("only.android.uni", "pub fn it(): i64 {\n    return 1\n}\n"),
            ("only.desktop.uni", "pub fn it(): i64 {\n    return 2\n}\n"),
            ("only.unix.uni", "pub fn it(): i64 {\n    return 3\n}\n"),
            ("direct.uni", "import notify.apple\n\nfn main() {}\n"),
            ("lonely.uni", "import few\n\nfn main() {\n    print(few.it())\n}\n"),
            ("few.windows.uni", "pub fn it(): i64 {\n    return 1\n}\n"),
        ],
    );
    for system in ["linux", "macos", "ios", "android"] {
        let out = s.uni(&["check", "main.uni", "--target", system], &[]);
        assert!(out.status.success(), "{}: {}", system, text(&out.stderr));
    }
    let out = s.uni(&["check", "main.uni", "--target", "windows"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("hello"), "{}", text(&out.stderr));
    // On this machine, the program prints its own system's word.
    let host = if cfg!(target_os = "macos") { "apple" } else if cfg!(target_os = "linux") { "linux" } else { "anywhere" };
    let out = s.uni(&["run", "main.uni"], &[]);
    assert_eq!(text(&out.stdout).trim(), host, "{}", text(&out.stderr));
    // `few` has a file for Windows only.
    let out = s.uni(&["check", "lonely.uni", "--target", "ios"], &[]);
    let err = text(&out.stderr);
    assert!(err.contains("E0509") && err.contains("`few` has no file for ios"), "{}", err);
    assert!(err.contains("it has few.windows.uni only; add few.ios.uni for ios, or few.uni"), "{}", err);
    // Two files (unix and desktop) for Linux and macOS; one for the others.
    let out = s.uni(&["check", "alone.uni", "--target", "linux"], &[]);
    let err = text(&out.stderr);
    assert!(err.contains("two files of `only` are for linux"), "{}", err);
    assert!(err.contains("only.unix.uni and only.desktop.uni") || err.contains("only.desktop.uni and only.unix.uni"), "{}", err);
    let out = s.uni(&["check", "alone.uni", "--target", "android"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    for system in ["windows", "ios"] {
        let out = s.uni(&["check", "alone.uni", "--target", system], &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    // The suffix is not part of the module's name.
    let out = s.uni(&["check", "direct.uni"], &[]);
    let err = text(&out.stderr);
    assert!(err.contains("notify.apple.uni is the file of `notify` for apple; write `import notify`"), "{}", err);
    // A file named on its own is checked for its system: Windows has no `hello` to miss here.
    let out = s.uni(&["check", "notify.windows.uni"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    // The folder: the Windows error is not this machine's, but every system's is found.
    let out = s.uni(&["check", "--all-targets", "main.uni"], &[]);
    let err = text(&out.stderr);
    assert!(err.contains("for windows:"), "{}", err);
}

/// The `ui` module's host is the file for the system built for (host.macos.uni on macOS,
/// host.ios.uni on iOS, host.android.uni on Android, host.uni elsewhere), so the AppKit code is in a macOS program only,
/// and checked for macOS from any machine. A program for iOS links Foundation and Metal, which
/// iOS has, and no AppKit, and its `ui.run` starts the UIKit host (`UIApplicationMain`); one for
/// Android waits for what its activity hears (compiler/std/native/ui_android.c). §12.2/target-files
#[test]
fn ui_host_for_each_system() {
    let s = Scratch::new(
        "ui-host",
        &[(
            "main.uni",
            "@experimental import ui\n\nstruct App implements ui.Component {\n    @state n: i64 = 0\n\n    fn view(self): ui.View<App> {\n        return Button(\"{self.n}\", on_click: (mut me) => me.n += 1)\n    }\n}\n\nfn main() {\n    ui.run(App {})\n}\n",
        )],
    );
    let out = s.uni(&["check", "--all-targets", "main.uni"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let c_for = |triple: &str| {
        let file = format!("{}.c", triple);
        let out = s.uni(&["build", "--emit-c", "--target", triple, "main.uni", "-o", &file], &[]);
        assert!(out.status.success(), "{}: {}", triple, text(&out.stderr));
        s.read(&file)
    };
    assert!(c_for("aarch64-apple-darwin").contains("std_ui__place_traffic_lights"));
    assert!(!c_for("x86_64-linux-gnu").contains("std_ui__place_traffic_lights"));
    let ios = c_for("aarch64-apple-ios-sim");
    assert!(!ios.contains("std_ui__place_traffic_lights") && !ios.contains("AppKit") && !ios.contains("OBJC_CLASS_$_NSWindow"));
    assert!(ios.contains("UIApplicationMain") && ios.contains("\\\"UIKit\\\"") && ios.contains("\\\"Foundation\\\"") && ios.contains("\\\"Metal\\\""));
    assert!(!ios.contains("the iOS window host is not built yet"));
    let android = c_for("aarch64-linux-android");
    assert!(android.contains("uni_android_ui_wait") && !android.contains("UIApplicationMain"));
    assert!(!c_for("x86_64-linux-gnu").contains("uni_android_ui_wait"));
    // The keyboard corrects, predicts and composes through the view's `UITextInput`.
    assert!(ios.contains("\"UITextInput\"") && ios.contains("\"setMarkedText:selectedRange:\"") && ios.contains("\"replaceRange:withText:\""));
}

/// A project's `assets` folder: read by path under `uni run`, from the folder so that a change
/// shows without building again; put into the executable by `uni build`, which then runs without
/// the folder; pictures for `ui.asset` sized from the file, PNG or JPEG (turned upright as its
/// EXIF orientation says); paths checked when compiling.
/// §12.3/assets §12.3/assets-read §12.3/assets-run-build §12.3/assets-errors §12.3/ui-asset
#[test]
fn assets_folder() {
    let icons = std::fs::read(root().join("compiler/tests/vector/ui_icons.png")).unwrap();
    // 45 by 37 as stored, to be turned a quarter: 37 by 45.
    let photo = std::fs::read(root().join("compiler/tests/jpeg/exif_6.jpg")).unwrap();
    let s = Scratch::new(
        "assets",
        &[
            ("uni.toml", "[package]\nname = \"pics\"\n"),
            ("assets/words.txt", "hello"),
            ("assets/flags/fr.txt", "bleu"),
            (
                "main.uni",
                "@experimental import assets\n\nfn main(): Result<void> {\n    print(assets.text(\"words.txt\")?)\n    print(assets.read(\"pics/icons.png\")?.len)\n    const code = \"fr\"\n    print(String.from_utf8(assets.read_named(\"flags/{code}.txt\")?)?)\n    if const e = assets.read_named(\"flags/xx.txt\").err() {\n        print(e.message)\n    }\n}\n",
            ),
            (
                "window.uni",
                "@experimental import ui\n\nstruct App implements ui.Component {\n    fn view(self): ui.View<App> {\n        return Column() {\n            Image(ui.asset(\"pics/icons.png\"), \"Icons\")\n            Image(ui.asset(\"pics/icons.png\"), \"Half\", width: 120)\n            Image(ui.asset(\"pics/photo.jpg\"), \"Photo\", width: 74)\n        }\n    }\n}\n\nfn main() {\n    ui.run(App {})\n}\n",
            ),
            ("wrong.uni", "@experimental import assets\n@experimental import ui\n\nfn main(): Result<void> {\n    const name = \"words.txt\"\n    print(assets.text(\"word.txt\")?)\n    print(assets.read(name)?.len)\n    print(ui.asset(\"words.txt\").width)\n    print(assets.read(\"../uni.toml\")?.len)\n    print(assets.read(\"flags\")?.len)\n}\n"),
        ],
    );
    std::fs::create_dir_all(s.path("assets/pics")).unwrap();
    std::fs::write(s.path("assets/pics/icons.png"), &icons).unwrap();
    std::fs::write(s.path("assets/pics/photo.jpg"), &photo).unwrap();
    let want = format!("hello\n{}\nbleu\nthere is no asset `flags/xx.txt` in the `assets` folder\n", icons.len());
    let out = s.uni(&["run", "main.uni"], &[]);
    assert_eq!(text(&out.stdout), want, "{}", text(&out.stderr));
    // Under `uni run` the folder is read: a changed file shows at once.
    std::fs::write(s.path("assets/words.txt"), "changed").unwrap();
    let out = s.uni(&["run", "main.uni"], &[]);
    assert!(text(&out.stdout).starts_with("changed\n"), "{}", text(&out.stderr));
    std::fs::write(s.path("assets/words.txt"), "hello").unwrap();
    let layout = "App 0,0 800x600\n  Column 0,0 800x234\n    Image (Icons) 0,0 800x96\n    Image (Half) 0,96 120x48\n    Image (Photo) 0,144 74x90\n";
    let headless = [("UNI_UI_HEADLESS", "1"), ("UNI_UI_DUMP", "layout")];
    let out = s.uni(&["run", "window.uni"], &headless);
    assert_eq!(text(&out.stdout).trim_end(), layout.trim_end(), "{}", text(&out.stderr));
    // Built, the program needs no folder.
    for (file, exe) in [("main.uni", "main-exe"), ("window.uni", "window-exe")] {
        let out = s.uni(&["build", file, "-o", exe], &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    std::fs::rename(s.path("assets"), s.path("moved")).unwrap();
    let run = |exe: &str, envs: &[(&str, &str)]| {
        let mut c = Command::new(s.path(exe));
        c.current_dir(&s.0).envs(envs.iter().copied());
        c.output().unwrap()
    };
    assert_eq!(text(&run("main-exe", &[]).stdout), want);
    assert_eq!(text(&run("window-exe", &headless).stdout).trim_end(), layout.trim_end());
    std::fs::rename(s.path("moved"), s.path("assets")).unwrap();
    // Paths are checked when compiling.
    let out = s.uni(&["check", "wrong.uni"], &[]);
    let err = text(&out.stderr);
    assert_eq!(err.matches("error[E0510]").count(), 5, "{}", err);
    for want in [
        "no asset `assets/word.txt`",
        "there is `assets/words.txt`",
        "the path given to `assets.read` is not written out",
        "`assets/words.txt` is not an image `ui` can show",
        "`../uni.toml` is not a path in the `assets` folder",
        "`assets/flags` is a folder",
    ] {
        assert!(err.contains(want), "{}: {}", want, err);
    }
}

/// Asset names are those of the folder, exactly: under `uni run` a name made while the program
/// runs cannot reach outside the folder or name a folder, a hidden file or one spelled other
/// than the folder spells it, which a built program would not have either; and a file of the
/// folder that cannot be read stops `uni build` rather than leaving the asset out.
/// §12.3/assets-run-build §12.3/assets-errors
#[test]
fn asset_names() {
    let s = Scratch::new(
        "asset-names",
        &[
            ("uni.toml", "[package]\nname = \"names\"\n"),
            ("secret.txt", "outside"),
            ("assets/words.txt", "hello"),
            ("assets/.hidden", "dot"),
            ("assets/flags/fr.txt", "bleu"),
            (
                "main.uni",
                "@experimental import assets\n\nfn main() {\n    for name in [\"words.txt\", \"flags/fr.txt\", \"../secret.txt\", \"flags/../words.txt\", \"/etc/hostname\", \"flags\", \"flags/\", \"flags//fr.txt\", \".hidden\", \"./words.txt\", \"\", \"Words.txt\"] {\n        match assets.read_named(name) {\n            Ok(b) => print(\"{name}: {b.len}\"),\n            Err(e) => print(e.message),\n        }\n    }\n}\n",
            ),
            ("hidden.uni", "@experimental import assets\n\nfn main(): Result<void> {\n    print(assets.text(\".hidden\")?)\n    print(assets.text(\"Words.txt\")?)\n}\n"),
        ],
    );
    let mut want = String::from("words.txt: 5\nflags/fr.txt: 4\n");
    for name in ["../secret.txt", "flags/../words.txt", "/etc/hostname", "flags", "flags/", "flags//fr.txt", ".hidden", "./words.txt", "", "Words.txt"] {
        want.push_str(&format!("there is no asset `{}` in the `assets` folder\n", name));
    }
    let out = s.uni(&["run", "main.uni"], &[]);
    assert_eq!(text(&out.stdout), want, "{}", text(&out.stderr));
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = s.uni(&["build", "main.uni", "-o", "main-exe"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&Command::new(s.path("main-exe")).current_dir(&s.0).output().unwrap().stdout), want);
    // A name the folder does not hold as written is an error when compiling.
    let out = s.uni(&["check", "hidden.uni"], &[]);
    let err = text(&out.stderr);
    assert_eq!(err.matches("error[E0510]").count(), 2, "{}", err);
    assert!(err.contains("no asset `assets/.hidden`") && err.contains("no asset `assets/Words.txt`") && err.contains("there is `assets/words.txt`"), "{}", err);
    // A file that cannot be read (not when the tests run as root, who can read it).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = s.path("assets/locked.txt");
        std::fs::write(&locked, "x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0)).unwrap();
        if std::fs::read(&locked).is_err() {
            let out = s.uni(&["build", "main.uni", "-o", "main-exe"], &[]);
            let err = text(&out.stderr);
            assert!(!out.status.success() && err.contains("locked.txt cannot be read"), "{}", err);
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    let _ = std::fs::remove_dir_all(&s.0);
}

/// Another build may remove an object file of this one from the shared cache before it links:
/// the object is made again. The C compiler here removes one itself, the first time it links.
#[cfg(unix)]
#[test]
fn an_object_removed_before_linking_is_made_again() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("lost-object", &[("main.uni", "import two\n\nfn main() {\n    print(two.two())\n}\n"), ("two.uni", "pub fn two(): i64 {\n    return 2\n}\n")]);
    let cc = s.path("cc.sh");
    let real = std::env::var("UNI_CC").ok().filter(|c| !c.is_empty()).unwrap_or_else(|| "cc".to_string());
    let script = format!(
        "#!/bin/sh\nif [ ! -e {0}/removed ]; then\n  for a in \"$@\"; do\n    case \"$a\" in\n      */cache/objects/*.o) rm \"$a\"; touch {0}/removed; break;;\n    esac\n  done\nfi\nexec {1} \"$@\"\n",
        s.0.display(),
        real
    );
    std::fs::write(&cc, script).unwrap();
    std::fs::set_permissions(&cc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = s.uni(&["run", "main.uni"], &[("UNI_CC", cc.to_str().unwrap()), ("UNI_CACHE_DIR", s.path("cache").to_str().unwrap())]);
    assert!(s.path("removed").exists(), "nothing was linked from the cache: {}", text(&out.stderr));
    assert_eq!((text(&out.stdout), out.status.success()), ("2\n".to_string(), true), "{}", text(&out.stderr));
}
