//! The conformance suite: `compiler/tests/conformance/`, one file per rule or group of rules of
//! SPEC.md, each starting with a comment that names the rules (`§6/int-div`) and says what they
//! require. `tests/spec_coverage.rs` checks that every rule has a test.
//!
//! A test is `NAME.uni`, or a folder `NAME/` with a `main.uni`, and its companions:
//!
//! - `NAME.out`: the program runs (`uni run`, a debug build) and prints exactly this.
//! - `NAME.err`: what it writes to standard error, exactly. Its exit status is then given by a
//!   `// exit: N` line (a panic is 101).
//! - `NAME.expected`: `uni check` prints exactly this on standard error. It exits with 1 if
//!   the text has an error, 0 if only warnings. Every fix an error offers must compile.
//! - `NAME.test.out`: `uni test` prints exactly this.
//!
//! A `// uni: ARGS` line replaces the command, as in `// uni: run --release`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .current_dir(root())
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .env_remove("NO_COLOR")
        .env_remove("FORCE_COLOR")
        .output()
        .expect("run uni")
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

/// The value of a `// KEY: value` line among the comments at the top of the source.
fn directive(src: &str, key: &str) -> Option<String> {
    let prefix = format!("// {}: ", key);
    src.lines().take_while(|l| l.starts_with("//") || l.trim().is_empty()).find_map(|l| l.strip_prefix(&prefix).map(|v| v.trim().to_string()))
}

/// Runs one test and returns what went wrong, if anything.
fn run_one(dir: &Path, name: &str) -> Vec<String> {
    let mut failures = vec![];
    let base = dir.join(name);
    let is_dir = base.is_dir();
    let rel = |p: &Path| p.strip_prefix(root()).unwrap().to_str().unwrap().to_string();
    let target = if is_dir { rel(&base) } else { rel(&base.with_extension("uni")) };
    let src_path = if is_dir { base.join("main.uni") } else { base.with_extension("uni") };
    let src = read(&src_path).unwrap_or_default();
    if !src.starts_with("// §") {
        failures.push(format!("{}: the first line must name the rules it tests, as `// §6/int-div: ...`", target));
    }
    let companion = |ext: &str| read(&dir.join(format!("{}.{}", name, ext)));
    let (out, err, expected, test_out) = (companion("out"), companion("err"), companion("expected"), companion("test.out"));
    if out.is_none() && err.is_none() && expected.is_none() && test_out.is_none() {
        failures.push(format!("{}: no .out, .err, .expected or .test.out beside it", target));
        return failures;
    }
    if let Some(want) = &expected {
        let o = uni(&["check", &target]);
        let got = String::from_utf8_lossy(&o.stderr);
        let want_code = if want.contains("error[") { 1 } else { 0 };
        if &got != want || o.status.code() != Some(want_code) {
            failures.push(format!("{}: `uni check` (exit {:?}, want {})\n--- got\n{}--- want\n{}", target, o.status.code(), want_code, got, want));
        }
    }
    if out.is_some() || err.is_some() {
        let words = directive(&src, "uni").unwrap_or_else(|| "run".to_string());
        let mut args: Vec<&str> = words.split_whitespace().collect();
        args.push(&target);
        let o = uni(&args);
        let (got_out, got_err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let want_code: i32 = directive(&src, "exit").map(|c| c.parse().expect("exit status")).unwrap_or(0);
        if let Some(want) = &out {
            if &got_out != want {
                failures.push(format!("{}: standard output\n--- got\n{}--- want\n{}--- stderr\n{}", target, got_out, want, got_err));
            }
        }
        let want_err = err.clone().unwrap_or_default();
        // A release build reports itself on standard error; only the program's own text counts.
        let got_err: String = got_err.lines().filter(|l| !l.starts_with("built ")).map(|l| format!("{}\n", l)).collect();
        if got_err != want_err {
            failures.push(format!("{}: standard error\n--- got\n{}--- want\n{}", target, got_err, want_err));
        }
        if o.status.code() != Some(want_code) {
            failures.push(format!("{}: exit status {:?}, want {}", target, o.status.code(), want_code));
        }
    }
    if let Some(want) = &test_out {
        let o = uni(&["test", &target]);
        let got = String::from_utf8_lossy(&o.stdout);
        if &got != want {
            failures.push(format!("{}: `uni test`\n--- got\n{}--- want\n{}--- stderr\n{}", target, got, want, String::from_utf8_lossy(&o.stderr)));
        }
    }
    failures
}

/// The tests of the suite, by name: each `.uni` file and each folder.
fn tests(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            let n = p.file_name()?.to_str()?.to_string();
            // A folder without a `main.uni` (`c/`) holds files other tests use.
            if p.is_dir() {
                p.join("main.uni").is_file().then_some(n)
            } else {
                n.strip_suffix(".uni").map(|s| s.to_string())
            }
        })
        .collect();
    names.sort();
    names
}

#[test]
fn conformance() {
    let dir = root().join("compiler/tests/conformance");
    let names = tests(&dir);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(vec![]);
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(name) = names.get(i) else { break };
                let f = run_one(&dir, name);
                failures.lock().unwrap().extend(f);
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} failures:\n\n{}", failures.len(), failures.join("\n\n"));
}

/// §3/keywords: the keywords are exactly the list in SPEC.md section 3. Each cannot name a
/// variable, and words that only look like keywords (`pkg`, `link`, `spawn`) can.
#[test]
fn keywords_are_the_listed_ones() {
    let spec = read(&root().join("SPEC.md")).unwrap();
    let at = spec.find("Keywords:").unwrap();
    let block = &spec[at..];
    let start = block.find("```\n").unwrap() + 4;
    let end = start + block[start..].find("```").unwrap();
    let keywords: Vec<&str> = block[start..end].split_whitespace().collect();
    assert!(keywords.len() > 30, "{:?}", keywords);
    let tmp = root().join(format!("compiler/target/tmp/keywords-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut failures = vec![];
    for word in keywords.iter().copied().chain(["pkg", "link", "spawn", "c", "let", "null_value"]) {
        let path = tmp.join("k.uni");
        std::fs::write(&path, format!("fn main() {{\n    const {} = 1\n}}\n", word)).unwrap();
        let o = uni(&["check", path.to_str().unwrap()]);
        let refused = !o.status.success() && String::from_utf8_lossy(&o.stderr).contains("E0001");
        let keyword = keywords.contains(&word);
        if refused != keyword {
            failures.push(format!("`{}`: keyword {}, refused as a name {}\n{}", word, keyword, refused, String::from_utf8_lossy(&o.stderr)));
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What Uni becomes in C (SPEC.md sections 16 and 17), on the release C of
/// `conformance/c/layout.uni` and the sizes it prints:
///
/// - §17/types: `i64` is `int64_t`, a struct keeps its field order, a plain enum is a C `enum`
///   (§9.2/layout), an enum with payloads a tag and a union, a small read-only parameter is
///   passed by value and a large one by pointer, a `mut` one as `T *restrict` unless a `shared mut`
///   object may hold a `T`, `str` and `[T]` are a pointer and a length, `String` and `List<T>` add a capacity, a generic function is one
///   `static` function per instantiation, `for i in a..b` is C's loop, a type with `drop` has a
///   `bool uni_live` (§10.7/c-flag), `shared T` points at a count and the value, `x?` tests and
///   returns, `List.filled` with zeros asks for zeroed memory, and `@reorder` enables reordering
///   for one function.
/// - §17/release-flags: release builds use `-O3` and `-ffp-contract=off`, so floating point is
///   never fused (§6/float-exact), and every build `-fno-strict-aliasing`.
/// - §16/costs: a view is a pointer and a length, an optional of a pointer-like type costs no
///   tag (§9.3/nullable), a `mut` name is a pointer (§10.3/mut-cost).
#[test]
fn generated_c() {
    let file = "compiler/tests/conformance/c/layout.uni";
    let tmp = root().join(format!("compiler/target/tmp/generated-c-{}.c", std::process::id()));
    let o = uni(&["build", "--release", "--emit-c", file, "-o", tmp.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let c = std::fs::read_to_string(&tmp).unwrap();
    let _ = std::fs::remove_file(&tmp);
    let order = |a: &str, b: &str| c.find(a).zip(c.find(b)).map(|(x, y)| x < y).unwrap_or(false);
    let checks: Vec<(&str, bool)> = vec![
        ("struct field order", order("    int64_t zeta;", "    float alpha;")),
        ("plain enum", c.contains("typedef enum Direction { Direction_North, Direction_South } Direction;")),
        ("tagged union", c.contains(".tag = Shape_Circle, .u.Circle =")),
        ("small read-only by value", c.contains("static int64_t fn_read_small(Point p_);")),
        ("large read-only by pointer", c.contains("static int64_t fn_read_big(Big *b_);")),
        ("mut as restrict", c.contains("static void fn_change(Big *restrict b_);")),
        ("mut inside shared mut", c.contains("static void fn_count(int64_t *hits_);")),
        ("views", c.contains("static int64_t fn_length(uni_str s_, uni_Slice_i64 xs_);") && c.contains("typedef struct uni_str {\n    const uint8_t *ptr;\n    int64_t len;\n} uni_str;")),
        ("String", c.contains("    int64_t len;\n    int64_t cap;\n} uni_String;")),
        ("one static function per instantiation", c.contains("static int64_t fn_ident__i64(int64_t x_);") && c.contains("static uni_str fn_ident__str(uni_str x_);")),
        ("range loop", c.contains("for (int64_t i_ = INT64_C(0), _end1 = INT64_C(10); i_ < _end1; i_++) {")),
        ("drop flag", c.contains("bool uni_live;") && c.contains(".fd = INT64_C(3), .uni_live = true")),
        ("shared", c.contains("struct uni_Rc_Point { int64_t strong; Point value; };")),
        ("try", c.contains("if (__builtin_expect(_r1.is_err, 0)) {")),
        ("zeroed list", c.contains("uni_List_i64_zeroed(INT64_C(1000))") && c.contains("uni_alloc_zeroed(")),
        ("reorder", c.contains("static UNI_REORDER_ATTR double fn_total(")),
    ];
    let failed: Vec<&str> = checks.iter().filter(|(_, ok)| !ok).map(|(n, _)| *n).collect();
    assert!(failed.is_empty(), "not in the generated C: {:?}", failed);
    let main = std::fs::read_to_string(root().join("compiler/src/main.rs")).unwrap();
    assert!(main.contains("flags.extend([\"-O3\".into(), \"-ffp-contract=off\".into()]);"), "release flags");
    assert!(main.contains("flags.push(\"-fno-strict-aliasing\".into());"), "no type-based aliasing");
    let run = uni(&["run", file]);
    let out = String::from_utf8_lossy(&run.stdout);
    // str, [i64], String, List, Box<Point>?, shared Point?; then Direction, Point, i64?, Handle.
    assert!(out.contains("\n16 16 24 24 8 8\n4 16 16 16\n"), "{}", out);
}

/// Every fix an error of the suite offers, applied to its file, gives a program that compiles.
#[test]
fn conformance_fixes_compile() {
    let dir = root().join("compiler/tests/conformance");
    let tmp = root().join(format!("compiler/target/tmp/conformance-fixes-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut failures = vec![];
    for name in tests(&dir) {
        let file = dir.join(format!("{}.uni", name));
        if !file.is_file() || !dir.join(format!("{}.expected", name)).exists() {
            continue;
        }
        let rel = file.strip_prefix(root()).unwrap().to_str().unwrap().to_string();
        let src = read(&file).unwrap();
        let o = uni(&["check", "--json", &rel]);
        let text = String::from_utf8_lossy(&o.stdout).to_string();
        // A fix mends its own error; a file with several is not expected to compile after one.
        if text.lines().filter(|l| l.contains("\"severity\":\"error\"")).count() != 1 {
            continue;
        }
        for line in text.lines() {
            let Some(fixes) = line.split_once("\"fixes\":") else { continue };
            for (i, fix) in fixes.1.split("{\"description\":").skip(1).enumerate() {
                let edits = parse_edits(fix);
                if edits.is_empty() {
                    continue;
                }
                let fixed = apply_edits(&src, &edits);
                let path = tmp.join(format!("{}_{}.uni", name, i));
                std::fs::write(&path, &fixed).unwrap();
                let r = uni(&["check", path.to_str().unwrap()]);
                if !r.status.success() {
                    failures.push(format!("fix {} of {} does not compile:\n{}\n{}", i + 1, name, fixed, String::from_utf8_lossy(&r.stderr)));
                }
            }
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The edits of one fix in `uni check --json` output: `(line, col, end_col, replace)`.
fn parse_edits(fix: &str) -> Vec<(usize, usize, usize, String)> {
    let mut edits = vec![];
    let Some(start) = fix.find("\"edits\":[") else { return edits };
    let mut rest = &fix[start + 9..];
    while let Some(obj) = rest.find('{') {
        let body = &rest[obj..];
        let num = |key: &str| -> usize {
            let k = format!("\"{}\":", key);
            let at = body.find(&k).unwrap() + k.len();
            body[at..].trim_start().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
        };
        let rep_at = body.find("\"replace\":\"").unwrap() + 11;
        let mut rep = String::new();
        let mut chars = body[rep_at..].char_indices();
        let mut end = 0;
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = rep_at + i + 1;
                    break;
                }
                '\\' => match chars.next().map(|(_, c)| c) {
                    Some('n') => rep.push('\n'),
                    Some('t') => rep.push('\t'),
                    Some('u') => {
                        let hex: String = (0..4).filter_map(|_| chars.next().map(|(_, c)| c)).collect();
                        rep.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                    }
                    Some(c) => rep.push(c),
                    None => {}
                },
                c => rep.push(c),
            }
        }
        edits.push((num("line"), num("col"), num("end_col"), rep));
        let close = body[end..].find('}').map(|i| end + i + 1).unwrap_or(body.len());
        rest = &body[close..];
        if rest.trim_start().starts_with(']') {
            break;
        }
    }
    edits
}

fn apply_edits(src: &str, edits: &[(usize, usize, usize, String)]) -> String {
    let mut lines: Vec<Vec<char>> = src.split('\n').map(|l| l.chars().collect()).collect();
    let mut es = edits.to_vec();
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
