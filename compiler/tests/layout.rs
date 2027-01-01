//! The flexbox layout of `std/layout.uni`, checked against Yoga (docs/std/layout.md).
//!
//! Two programs read the same cases and print the same frames: `layout/layout_driver.uni`, with
//! `layout`, and `layout/yoga_driver.cpp`, with Yoga. A case is lines of words:
//!
//! ```text
//! case NAME
//! avail WIDTH HEIGHT         the space given to `compute`; `u` for none
//! scale S                    the pixel grid (optional; 1 by default, 0 for no rounding)
//! node ID PARENT key=value…  nodes in order from 0, the root's parent -1
//! set ID key=value…          changes a style, for the next `compute`
//! compute                    lays out and prints every frame (again after the first: `pass N`)
//! expect ID X Y W H          a frame the case must give (read by these tests only)
//! end                        lays out, unless a `compute` did
//! ```
//!
//! Style keys are `dir`, `justify`, `ai`, `as`, `ac`, `wrap`, `pos`, `display`, `overflow`,
//! `grow`, `shrink`, `basis`, `w`, `h`, `minw`, `minh`, `maxw`, `maxh`, `ar`, margins `ml mt mr
//! mb`, paddings `pl…`, borders `bl…`, insets `left top right bottom`, gaps `gapc gapr`; lengths
//! are `auto`, `12` or `50%`. A leaf may have `content=W,H`, a size of its own, or `text=5,3,7`,
//! words of those lengths measured as Yoga's tests measure text.
//!
//! - `yoga_fixtures`: Yoga's own generated conformance tests, converted by
//!   `layout/convert_yoga_tests.py` into `layout/yoga_fixtures.txt` with their expected frames,
//!   and the hand-written `layout/cases.txt`, whose frames Yoga gave; and `layout/own_cases.txt`,
//!   where `layout` differs from Yoga on purpose. These need no Yoga.
//! - `relayout_matches_fresh_layout`: random trees laid out, changed and laid out again, which
//!   must give the frames of the changed tree laid out afresh: the caches keep nothing stale.
//! - `yoga_differential`: random trees laid out by both, frame by frame. It needs a Yoga source
//!   tree (`UNI_YOGA_DIR`, or `compiler/target/yoga-v3.2.1`, which `layout/fetch_yoga.sh` makes)
//!   and a C++ compiler, and says so and passes where either is missing. `UNI_LAYOUT_CASES` sets
//!   how many trees (default 3000). The inputs are kept in `compiler/target/layout-test`.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn target() -> PathBuf {
    root().join("compiler/target/layout-test")
}

/// Builds the Uni driver once per test process, in release.
fn uni_driver() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            std::fs::create_dir_all(target()).unwrap();
            let tmp = target().join(format!("layout_driver_{}", std::process::id()));
            let out = Command::new(env!("CARGO_BIN_EXE_uni"))
                .args(["build", "--release", "compiler/tests/layout/layout_driver.uni", "-o"])
                .arg(&tmp)
                .current_dir(root())
                .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
                .output()
                .expect("run uni");
            assert!(out.status.success(), "building the layout driver failed:\n{}", String::from_utf8_lossy(&out.stderr));
            let exe = target().join("layout_driver");
            std::fs::rename(&tmp, &exe).unwrap();
            exe
        })
        .clone()
}

/// What a driver printed for one case: the frames of each pass, and the notes `layout_driver`
/// adds from `layout.Stats` where its frames may rightly differ from Yoga's:
///
/// - `saturated`: a line where every item that grows or shrinks reached its limit in the first
///   of the two passes that share out the space, so that the factors left add up to nothing.
///   Yoga's `f32` sums leave a rounding error there, of either sign, and its sizes then depend
///   on that sign; `layout` takes the sum as nothing, as Yoga does when it rounds to exactly 0.
/// - `owner`: a node with percentages laid out again because its parent's size changed, where
///   Yoga's cache gives the size worked out for the parent's earlier size.
/// - `kept`: a flex basis kept from earlier in the same layout though its space changed since,
///   as Yoga keeps it; the frames then depend on which sizes the caches answered.
struct Output {
    passes: Vec<Vec<[f64; 4]>>,
    notes: Vec<String>,
}

impl Output {
    fn last(&self) -> &Vec<[f64; 4]> {
        self.passes.last().unwrap()
    }
}

/// Runs a driver on `input` and reads what it printed, by case.
fn run(exe: &Path, input: &str) -> BTreeMap<String, Output> {
    let mut child = Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("run driver");
    let mut stdin = child.stdin.take().unwrap();
    let text = input.to_string();
    let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(out.status.success(), "{} failed:\n{}", exe.display(), String::from_utf8_lossy(&out.stderr));
    let mut cases: BTreeMap<String, Output> = BTreeMap::new();
    let mut name = String::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[0] {
            "case" => {
                name = words[1].to_string();
                cases.insert(name.clone(), Output { passes: vec![vec![]], notes: vec![] });
            }
            "pass" => cases.get_mut(&name).unwrap().passes.push(vec![]),
            "saturated" | "owner" | "kept" => cases.get_mut(&name).unwrap().notes.push(words[0].to_string()),
            _ => {
                let v: Vec<f64> = words[1..5].iter().map(|w| number(w)).collect();
                cases.get_mut(&name).unwrap().passes.last_mut().unwrap().push([v[0], v[1], v[2], v[3]]);
            }
        }
    }
    cases
}

fn number(w: &str) -> f64 {
    if w.trim_start_matches('-').eq_ignore_ascii_case("nan") {
        return f64::NAN;
    }
    w.parse().unwrap_or_else(|_| panic!("not a number: {}", w))
}

/// The frames each case expects, from its `expect` lines.
fn expected(input: &str) -> BTreeMap<String, Vec<(usize, [f64; 4])>> {
    let mut out: BTreeMap<String, Vec<(usize, [f64; 4])>> = BTreeMap::new();
    let mut name = String::new();
    for line in input.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first() {
            Some(&"case") => {
                name = words[1].to_string();
                out.insert(name.clone(), vec![]);
            }
            Some(&"expect") => {
                let v: Vec<f64> = words[2..6].iter().map(|w| w.parse().unwrap()).collect();
                out.get_mut(&name).unwrap().push((words[1].parse().unwrap(), [v[0], v[1], v[2], v[3]]));
            }
            _ => {}
        }
    }
    out
}

/// Frames agree within a hundredth of a pixel: Yoga works in `f32` and `layout` in `f64`.
fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x.is_nan() && y.is_nan()) || x == y || (x - y).abs() <= 0.01 + 1e-5 * x.abs().max(y.abs()))
}

/// The first node whose frames differ, with both.
fn first_difference(a: &[[f64; 4]], b: &[[f64; 4]]) -> Option<(usize, [f64; 4], [f64; 4])> {
    a.iter().zip(b.iter()).enumerate().find(|(_, (x, y))| !close(**x, **y)).map(|(i, (x, y))| (i, *x, *y))
}

/// The text of one case of `input`, for a failure message.
fn case_text(input: &str, name: &str) -> String {
    let start = input.find(&format!("case {}\n", name)).unwrap();
    let end = input[start..].find("\nend").map(|e| start + e + 4).unwrap_or(input.len());
    input[start..end].to_string()
}

const FIXTURES: [&str; 2] = ["compiler/tests/layout/yoga_fixtures.txt", "compiler/tests/layout/cases.txt"];

/// Not given to Yoga, which lays these out otherwise.
const OWN: &str = "compiler/tests/layout/own_cases.txt";

#[test]
fn yoga_fixtures() {
    let exe = uni_driver();
    let mut failures = vec![];
    let mut checked = 0;
    for file in FIXTURES.into_iter().chain([OWN]) {
        let input = std::fs::read_to_string(root().join(file)).unwrap();
        let got = run(&exe, &input);
        for (name, frames) in expected(&input) {
            let last = got[&name].last();
            checked += 1;
            for (id, want) in frames {
                if !close(last[id], want) {
                    failures.push(format!("{}: node {} is {:?}, want {:?}\n{}", name, id, last[id], want, case_text(&input, &name)));
                    break;
                }
            }
        }
    }
    eprintln!("{} cases checked", checked);
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), checked, failures.join("\n\n"));
}

// ---- Random trees.

/// xorshift64*, so that every run makes the same trees.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed | 1);
        r.next();
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

/// A length: points most often, a percentage or `auto` sometimes.
fn length(r: &mut Rng, max: u64, auto: bool) -> String {
    let roll = r.below(10);
    if auto && roll == 0 {
        "auto".to_string()
    } else if roll <= 2 {
        format!("{}%", r.below(101))
    } else if roll == 3 {
        format!("{}.5", r.below(max))
    } else {
        format!("{}", r.below(max))
    }
}

/// The style words of one node; `baseline` lets it align by baselines.
fn style(r: &mut Rng, is_root: bool, leaf: bool, baseline: bool) -> Vec<String> {
    let mut w = vec![];
    let add = |w: &mut Vec<String>, k: &str, v: String| w.push(format!("{}={}", k, v));
    if r.chance(60) {
        add(&mut w, "dir", r.pick(&["row", "column", "row-reverse", "column-reverse", "row"]).into());
    }
    if r.chance(40) {
        add(&mut w, "justify", r.pick(&["start", "center", "end", "space-between", "space-around", "space-evenly"]).into());
    }
    let aligns: &[&str] = if baseline { &["start", "center", "end", "stretch", "baseline"] } else { &["start", "center", "end", "stretch"] };
    if r.chance(40) {
        add(&mut w, "ai", r.pick(aligns).into());
    }
    if r.chance(25) {
        add(&mut w, "as", r.pick(aligns).into());
    }
    if r.chance(30) {
        add(&mut w, "wrap", r.pick(&["wrap", "wrap-reverse", "wrap"]).into());
        if r.chance(60) {
            add(&mut w, "ac", r.pick(&["start", "center", "end", "stretch", "space-between", "space-around", "space-evenly"]).into());
        }
    }
    if !is_root && r.chance(12) {
        add(&mut w, "pos", "absolute".into());
        for k in ["left", "top", "right", "bottom"] {
            if r.chance(35) {
                let v = length(r, 60, false);
                add(&mut w, k, v);
            }
        }
    } else if !is_root && r.chance(10) {
        let k = r.pick(&["left", "top", "right", "bottom"]);
        let v = length(r, 30, false);
        add(&mut w, k, v);
    }
    if !is_root && r.chance(4) {
        add(&mut w, "display", "none".into());
    }
    if r.chance(8) {
        add(&mut w, "overflow", r.pick(&["scroll", "hidden"]).into());
    }
    if !is_root && r.chance(40) {
        add(&mut w, "grow", r.pick(&["1", "2", "0.5", "3"]).into());
    }
    if !is_root && r.chance(35) {
        add(&mut w, "shrink", r.pick(&["1", "2", "0.5"]).into());
    }
    if !is_root && r.chance(20) {
        let v = length(r, 150, true);
        add(&mut w, "basis", v);
    }
    // Not a minimum and a maximum on one axis, which may conflict: Yoga then gives the maximum
    // or the minimum by how its `f32` arithmetic rounds the size before comparing.
    for (k, p, max) in [("w", 45, 300), ("h", 40, 300), ("minw", 10, 150), ("minh", 10, 150), ("maxw", 10, 250), ("maxh", 10, 250)] {
        let other = if k.starts_with("max") { format!("min{}=", &k[3..]) } else { String::new() };
        if r.chance(p) && (other.is_empty() || !w.iter().any(|x| x.starts_with(&other))) {
            let v = length(r, max, k == "w" || k == "h");
            add(&mut w, k, v);
        }
    }
    if r.chance(8) {
        add(&mut w, "ar", r.pick(&["0.5", "1", "1.5", "2"]).into());
    }
    for (prefix, p, max, percent) in [("m", 12, 20, true), ("p", 12, 20, true), ("b", 10, 6, false)] {
        for side in ["l", "t", "r", "b"] {
            if r.chance(p) {
                let v = if prefix == "m" && r.chance(10) {
                    "auto".to_string()
                } else if percent && r.chance(15) {
                    format!("{}%", r.below(20))
                } else {
                    format!("{}", r.below(max))
                };
                add(&mut w, &format!("{}{}", prefix, side), v);
            }
        }
    }
    for k in ["gapc", "gapr"] {
        if r.chance(15) {
            let v = if r.chance(15) { format!("{}%", r.below(10)) } else { format!("{}", r.below(15)) };
            add(&mut w, k, v);
        }
    }
    if leaf {
        if r.chance(25) {
            let words: Vec<String> = (0..1 + r.below(8)).map(|_| format!("{}", r.below(9))).collect();
            add(&mut w, "text", words.join(","));
        } else if r.chance(12) {
            add(&mut w, "content", format!("{},{}", r.below(120), r.below(80)));
        }
    }
    w
}

/// Each node's parent and style words, the root first.
struct Tree {
    nodes: Vec<(i64, Vec<String>)>,
}

impl Tree {
    fn is_leaf(&self, id: usize) -> bool {
        !self.nodes.iter().any(|(p, _)| *p == id as i64)
    }

    fn text(&self) -> String {
        self.nodes.iter().enumerate().map(|(id, (parent, words))| format!("node {} {} {}\n", id, parent, words.join(" "))).collect()
    }
}

/// Up to about 34 nodes, four levels deep.
fn random_tree(r: &mut Rng, baseline: bool) -> Tree {
    let mut tree = Tree { nodes: vec![(-1, vec![])] };
    let mut order = vec![(0usize, 0u32)];
    let max_nodes = 4 + r.below(30) as usize;
    let mut i = 0;
    while i < order.len() {
        let (n, depth) = order[i];
        i += 1;
        let count = if depth >= 4 { 0 } else { r.below(if depth == 0 { 6 } else { 5 }) as usize };
        for _ in 0..count {
            if tree.nodes.len() >= max_nodes {
                break;
            }
            order.push((tree.nodes.len(), depth + 1));
            tree.nodes.push((n as i64, vec![]));
        }
    }
    for id in 0..tree.nodes.len() {
        tree.nodes[id].1 = style(r, id == 0, tree.is_leaf(id), baseline);
    }
    tree
}

/// A case's first lines: the space given, of a third of the trees unlimited, and the pixel
/// grid, sometimes fractional and sometimes none.
fn header(r: &mut Rng, name: &str) -> String {
    let w = if r.chance(70) { format!("{}", 100 + r.below(400)) } else { "u".to_string() };
    let h = if r.chance(60) { format!("{}", 100 + r.below(400)) } else { "u".to_string() };
    let scale = r.pick(&["1", "1", "1", "2", "3", "1.5", "0"]);
    format!("case {}\navail {} {}\nscale {}\n", name, w, h, scale)
}

fn cases_count() -> usize {
    std::env::var("UNI_LAYOUT_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(3000)
}

/// Random trees, the same on every run.
fn random_cases(n: usize, seed: u64) -> String {
    let mut out = String::new();
    for i in 0..n {
        let mut r = Rng::new(seed + i as u64 * 7919);
        let tree = random_tree(&mut r, true);
        out.push_str(&header(&mut r, &format!("random{}", i)));
        out.push_str(&tree.text());
        out.push_str("end\n");
    }
    out
}

/// Each tree is laid out, some styles change, and it is laid out again, which must give the
/// frames of the changed tree laid out once. Not with baseline alignment, whose baselines Yoga
/// reads from positions an earlier layout left. Nor where the driver notes a flex basis `kept`
/// or an `owner` change (see `Output`): Yoga's algorithm reuses those within one layout, so
/// that a fresh layout's frames there depend on the order its caches were filled in. Yoga
/// itself gives a relayout different from a fresh layout in about one tree in four here, as its
/// cache ignores the owner's size and its rounding changes the positions it reads.
#[test]
fn relayout_matches_fresh_layout() {
    let exe = uni_driver();
    let mut again = String::new();
    let mut fresh = String::new();
    for i in 0..600 {
        let mut r = Rng::new(0x5eed + i as u64 * 104729);
        let mut tree = random_tree(&mut r, false);
        let head = header(&mut r, &format!("relayout{}", i));
        again.push_str(&head);
        again.push_str(&tree.text());
        again.push_str("compute\n");
        for _ in 0..1 + r.below(3) {
            let id = r.below(tree.nodes.len() as u64) as usize;
            // The new words follow the old, and a later word for a key wins.
            let changed: Vec<String> = style(&mut r, id == 0, false, false);
            if changed.is_empty() {
                continue;
            }
            again.push_str(&format!("set {} {}\n", id, changed.join(" ")));
            tree.nodes[id].1.extend(changed);
            if r.chance(50) {
                again.push_str("compute\n");
            }
        }
        again.push_str("compute\nend\n");
        fresh.push_str(&head);
        fresh.push_str(&tree.text());
        fresh.push_str("end\n");
    }
    std::fs::create_dir_all(target()).unwrap();
    std::fs::write(target().join("relayout_cases.txt"), &again).unwrap();
    std::fs::write(target().join("relayout_fresh.txt"), &fresh).unwrap();
    let got = run(&exe, &again);
    let want = run(&exe, &fresh);
    let mut failures = vec![];
    let mut kept = 0;
    for (name, out) in &got {
        // Within a pixel of the grid: a node measured again keeps an earlier size when the
        // space given rounds to the same pixels, as in Yoga, so its edges may round apart.
        let scale: f64 = case_text(&again, name).lines().find_map(|l| l.strip_prefix("scale ")).unwrap().parse().unwrap();
        let pixel = if scale > 0.0 { 1.0 / scale } else { 0.0 };
        let apart = out.last().iter().zip(want[name].last().iter()).position(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| (p - q).abs() > pixel + 0.01));
        if apart.is_none() {
            continue;
        }
        let Some((id, a, b)) = first_difference(out.last(), want[name].last()) else { continue };
        if out.notes.iter().chain(want[name].notes.iter()).any(|n| n == "kept" || n == "owner") {
            kept += 1;
            continue;
        }
        failures.push(format!("{}: node {} is {:?} after relayout, {:?} fresh\n{}", name, id, a, b, case_text(&again, name)));
    }
    eprintln!("{} of {} relayouts match a fresh layout; {} differ where noted", got.len() - kept - failures.len(), got.len(), kept);
    assert!(failures.is_empty(), "{} of {} relayouts differ:\n\n{}", failures.len(), got.len(), failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n\n"));
}

/// Builds the Yoga driver against the Yoga sources, once; `None` where there are none or no
/// C++ compiler.
fn yoga_driver() -> Option<PathBuf> {
    let yoga = std::env::var_os("UNI_YOGA_DIR").map(PathBuf::from).unwrap_or_else(|| root().join("compiler/target/yoga-v3.2.1"));
    if !yoga.join("yoga/Yoga.h").is_file() {
        skipped!("no Yoga sources at {} (compiler/tests/layout/fetch_yoga.sh fetches them)", yoga.display());
        return None;
    }
    let cxx = std::env::var("CXX").unwrap_or_else(|_| "c++".to_string());
    let mut sources = vec![root().join("compiler/tests/layout/yoga_driver.cpp")];
    let dirs = std::iter::once(yoga.join("yoga")).chain(std::fs::read_dir(yoga.join("yoga")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()));
    for dir in dirs {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "cpp") {
                sources.push(p);
            }
        }
    }
    sources.sort();
    std::fs::create_dir_all(target()).unwrap();
    let exe = target().join("yoga_driver");
    let newest = sources.iter().filter_map(|s| s.metadata().and_then(|m| m.modified()).ok()).max();
    let built = exe.metadata().and_then(|m| m.modified()).ok();
    if built.is_none() || newest > built {
        let tmp = target().join(format!("yoga_driver_{}", std::process::id()));
        let out = match Command::new(&cxx).args(["-std=c++20", "-O2", "-w"]).arg("-I").arg(&yoga).args(&sources).arg("-o").arg(&tmp).output() {
            Ok(o) => o,
            Err(e) => {
                skipped!("no C++ compiler ({}): {}", cxx, e);
                return None;
            }
        };
        assert!(out.status.success(), "building Yoga failed:\n{}", String::from_utf8_lossy(&out.stderr));
        std::fs::rename(&tmp, &exe).unwrap();
    }
    Some(exe)
}

#[test]
fn yoga_differential() {
    let Some(yoga) = yoga_driver() else { return };
    let exe = uni_driver();
    // The fixtures through the Yoga driver: the driver reads cases as `layout_driver` does.
    for file in FIXTURES {
        let input = std::fs::read_to_string(root().join(file)).unwrap();
        let got = run(&yoga, &input);
        for (name, frames) in expected(&input) {
            for (id, want) in frames {
                let f = got[&name].last()[id];
                assert!(close(f, want), "{}: Yoga gives {:?} for node {}, the case expects {:?}", name, f, id, want);
            }
        }
    }
    let n = cases_count();
    let input = random_cases(n, 0x1a70);
    std::fs::write(target().join("random_cases.txt"), &input).unwrap();
    let ours = run(&exe, &input);
    let theirs = run(&yoga, &input);
    let mut failures = vec![];
    let mut frames = 0;
    let mut explained: BTreeMap<String, usize> = BTreeMap::new();
    for (name, out) in &theirs {
        let want = &out.passes[0];
        frames += want.len();
        let Some((id, a, b)) = first_difference(&ours[name].passes[0], want) else { continue };
        if let Some(note) = ours[name].notes.first() {
            *explained.entry(note.clone()).or_default() += 1;
            continue;
        }
        failures.push(format!("{}: node {} is {:?}, Yoga {:?}\n{}", name, id, a, b, case_text(&input, name)));
    }
    let differ: usize = explained.values().sum();
    eprintln!("{} of {} random trees ({} frames) agree with Yoga; {} differ where noted: {:?}", n - differ - failures.len(), n, frames, differ, explained);
    assert!(failures.is_empty(), "{} of {} trees differ; the first:\n\n{}", failures.len(), n, failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n\n"));
    // The notes account for a few trees in a hundred; many more would be a change to look at.
    assert!(differ * 100 <= n * 5, "{} of {} trees differ from Yoga where noted: {:?}", differ, n, explained);
}
