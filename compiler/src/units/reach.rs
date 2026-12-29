//! What each test of a program can reach, as a hash: `uni test` runs a test again only when that
//! changed (SPEC.md section 20, `--changed`).
//!
//! It follows names through the generated C, as `split` does to find what a unit needs. Starting
//! from a test's own function, each name in its text leads to a definition (a function, a
//! helper, a method table), to a declaration and to types, whose texts name more. What C calls
//! through a pointer is named where the pointer is made, so it's reached too. What C finds
//! by its symbol, an `@export fn`, counts as reached by every test that reaches a C function.
//!
//! A text counts by what it says, less two things that change without the code changing: where
//! in its file a check is, which `Options::mark_places` marks, and a test's number among the
//! tests of its file.

use std::collections::{HashMap, HashSet};

use super::{declared_items, defined_name, object_name, proto_name, top_level};
use crate::codegen::{Parts, PLACE_END, PLACE_START};
use crate::sha256::Sha256;

/// A piece of the program's C: a hash of its text and the names in it.
struct Piece<'a> {
    hash: String,
    names: Vec<&'a str>,
}

impl<'a> Piece<'a> {
    fn new(text: &'a str) -> Piece<'a> {
        let (text, mut names) = plain(text);
        names.sort_unstable();
        names.dedup();
        let mut h = Sha256::new();
        h.update(text.as_bytes());
        Piece { hash: h.hex(), names }
    }
}

/// A text without the places of its checks and the numbers of tests, and the names in it. Words
/// in string literals count as names, which can only add to what is reached.
fn plain(text: &str) -> (String, Vec<&str>) {
    let b = text.as_bytes();
    let (mut out, mut names) = (String::with_capacity(text.len()), vec![]);
    let (mut i, mut copied) = (0, 0);
    let mut in_string = false;
    while i < b.len() {
        let c = b[i];
        if c == PLACE_START as u8 {
            out.push_str(&text[copied..i]);
            i = text[i..].find(PLACE_END).map_or(b.len(), |n| i + n + 1);
            copied = i;
        } else if c == b'\\' && in_string {
            i += 2;
        } else if c == b'"' {
            // Not the character `'"'`.
            in_string = in_string != !(i > 0 && b[i - 1] == b'\'' && b.get(i + 1) == Some(&b'\''));
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let name = &text[start..i];
            names.push(name);
            // `uni_test_12`, and `uni_closure_uni_test_12_1` for a closure in it.
            if let Some(at) = name.find(TEST).filter(|_| !in_string) {
                let from = start + at + TEST.len();
                let digits = b[from..i].iter().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0 {
                    out.push_str(&text[copied..from]);
                    out.push('#');
                    copied = from + digits;
                }
            }
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    (out, names)
}

const TEST: &str = "uni_test_";

/// The name a definition defines, whatever `#if` or `#endif` comes before it.
fn name_of(item: &str) -> &str {
    let at = item.split_inclusive('\n').take_while(|l| l.starts_with('#') || l.trim().is_empty()).map(|l| l.len()).sum::<usize>();
    defined_name(&item[at..])
}

/// For each of `roots`, the C names of a program's tests, a hash of all it reaches; for a
/// program that is one test, `None` stands for its `main`. An answer is `None` where a name
/// leads nowhere, so that nobody can say what the test reaches.
pub fn hashes(parts: &Parts, fns: &[&str], roots: &[Option<&str>]) -> Vec<Option<String>> {
    let mut pieces: Vec<Piece> = vec![];
    let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    // What every test has: what this doesn't understand.
    let mut always: Vec<usize> = vec![];
    let mut defined: HashSet<&str> = HashSet::new();
    let mut c_functions: HashSet<&str> = HashSet::new();
    let mut exports: Vec<&str> = vec![];
    for (declares, text) in declared_items(&parts.fwd).into_iter().chain(declared_items(&parts.defs)) {
        for &n in &declares {
            by_name.entry(n).or_default().push(pieces.len());
            defined.insert(n);
        }
        if declares.is_empty() {
            always.push(pieces.len());
        }
        pieces.push(Piece::new(text));
    }
    let mut promised: Vec<&str> = vec![];
    for line in parts.protos.split_inclusive('\n').filter(|l| !l.trim().is_empty()) {
        // Around what only Apple's systems have; the line between them says which.
        if line.starts_with("#if defined(__APPLE__)") || line.starts_with("#endif") {
            continue;
        }
        let name = if line.contains('(') { proto_name(line) } else { object_name(line) };
        match name.filter(|_| !line.starts_with('#')) {
            Some(n) => {
                by_name.entry(n).or_default().push(pieces.len());
                if line.starts_with("extern ") {
                    c_functions.insert(n);
                } else {
                    promised.push(n);
                }
            }
            None => always.push(pieces.len()),
        }
        pieces.push(Piece::new(line));
    }
    // A function's text may define more than the function: an async one has a frame and a poll
    // function too. Whichever is named, all of it counts.
    let written = fns.iter().copied().zip(&parts.fns).map(|(name, (_, text))| (std::iter::once(name).chain(top_level(text).into_iter().map(name_of)).collect::<Vec<_>>(), text.as_str()));
    let helpers = top_level(&parts.helpers).into_iter().chain(top_level(&parts.tail)).map(|text| (vec![name_of(text)], text));
    for (mut names, text) in written.chain(helpers) {
        names.retain(|n| !n.is_empty());
        names.dedup();
        if names.is_empty() {
            always.push(pieces.len());
        }
        for name in names {
            by_name.entry(name).or_default().push(pieces.len());
            defined.insert(name);
            if name.starts_with("uni_export_") {
                exports.push(name);
            }
        }
        pieces.push(Piece::new(text));
    }
    let nowhere: HashSet<&str> = promised.into_iter().filter(|n| !defined.contains(n)).collect();
    let main = pieces.len();
    if roots.contains(&None) {
        pieces.push(Piece::new(&parts.main));
    }
    // Names to numbers, once for all the tests.
    let mut leads: Vec<Vec<usize>> = Vec::with_capacity(pieces.len());
    let (mut lost, mut calls_c) = (vec![false; pieces.len()], vec![false; pieces.len()]);
    for (i, p) in pieces.iter().enumerate() {
        leads.push(p.names.iter().filter_map(|n| by_name.get(n)).flatten().copied().collect());
        lost[i] = p.names.iter().any(|n| nowhere.contains(n));
        calls_c[i] = p.names.iter().any(|n| c_functions.contains(n));
    }
    let exports: Vec<usize> = exports.iter().filter_map(|n| by_name.get(n)).flatten().copied().collect();
    let mut seen = vec![usize::MAX; pieces.len()];
    let mut out = vec![];
    for (k, root) in roots.iter().enumerate() {
        let mut stack: Vec<usize> = always.clone();
        match root {
            Some(name) if defined.contains(name) => stack.extend(&by_name[name]),
            Some(_) => {
                out.push(None);
                continue;
            }
            None => stack.push(main),
        }
        let mut reached: Vec<&str> = vec![];
        let (mut known, mut c) = (true, false);
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i], k) == k {
                continue;
            }
            reached.push(&pieces[i].hash);
            known &= !lost[i];
            if calls_c[i] && !c {
                c = true;
                stack.extend(&exports);
            }
            stack.extend(&leads[i]);
        }
        reached.sort_unstable();
        reached.dedup();
        let mut h = Sha256::new();
        for r in reached {
            h.update(r.as_bytes());
        }
        out.push(known.then(|| h.hex()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> String {
        plain(t).0
    }

    #[test]
    fn what_a_text_says() {
        let at = |place: &str| format!("uni_check(i, {}{}{});", PLACE_START, place, PLACE_END);
        assert_eq!(text(&at("12, 3")), text(&at("1000040, 9")));
        assert_ne!(text("f(x, 3, 4)"), text("f(x, 3, 5)"));
        assert_eq!(text("uni_closure_uni_test_3_1(uni_test_3)"), text("uni_closure_uni_test_12_1(uni_test_12)"));
        assert_ne!(text("uni_closure_uni_test_3_1()"), text("uni_closure_uni_test_3_2()"));
        // What a test says is part of it, whatever it looks like.
        assert_ne!(text("print(\"uni_test_3\")"), text("print(\"uni_test_4\")"));
        assert_ne!(text("p(\"\\\"\", \"uni_test_3\")"), text("p(\"\\\"\", \"uni_test_4\")"));
        assert_eq!(plain("a(b_1, 0x1f, \"c d\");").1, ["a", "b_1", "c", "d"]);
    }

    #[test]
    fn what_a_test_reaches() {
        let parts = |double: &str, size: &str, table: &str, extra: &str| Parts {
            runtime: String::new(),
            prelude: String::new(),
            fwd: "typedef struct Box Box;\n".into(),
            defs: format!("struct Box {{ {} n; }};\n", size),
            protos: format!("static int double_(int x);\nstatic int uni_test_1(void);\nstatic int uni_test_2(void);\nstatic const uni_vt vt;\nstatic int area(Box *b);\nextern int uni_ext_c(void) __asm__(\"c\");\nint uni_export_back(void) __asm__(\"back\");\n{}", extra),
            helpers: format!("static const uni_vt vt = {{ {} }};\n\nint uni_export_back(void) {{\n    return double_(1);\n}}\n\n", table),
            fns: vec![(0, format!("static int double_(int x) {{\n    return {};\n}}\n", double)), (1, "static int area(Box *b) {\n    return b->n;\n}\n".into()), (2, "static int uni_test_1(void) {\n    return double_(2);\n}\n".into()), (3, "static int uni_test_2(void) {\n    return call(&vt);\n}\n".into())],
            tail: String::new(),
            main: String::new(),
        };
        let run = |p: &Parts| hashes(p, &["double_", "area", "uni_test_1", "uni_test_2"], &[Some("uni_test_1"), Some("uni_test_2")]).into_iter().map(|h| h.unwrap()).collect::<Vec<_>>();
        let base = run(&parts("2 * x", "int", "area", ""));
        let changed = |p: Parts| run(&p).iter().zip(&base).map(|(a, b)| a != b).collect::<Vec<_>>();
        assert_eq!(changed(parts("2 * x", "int", "area", "")), [false, false]);
        assert_eq!(changed(parts("x + x", "int", "area", "")), [true, false], "a function called");
        assert_eq!(changed(parts("2 * x", "long", "area", "")), [false, true], "a type, through a method in a table");
        assert_eq!(changed(parts("2 * x", "int", "uni_ext_c", "")), [false, true], "a table");
        // Through C, which may call what is exported.
        let c = run(&parts("2 * x", "int", "uni_ext_c", ""));
        assert_ne!(run(&parts("x + x", "int", "uni_ext_c", ""))[1], c[1]);
        // A declaration of something nobody defines.
        let lost = parts("gone(x)", "int", "area", "static int gone(int x);\n");
        assert_eq!(hashes(&lost, &["double_", "area", "uni_test_1", "uni_test_2"], &[Some("uni_test_1")]), [None]);
    }
}
