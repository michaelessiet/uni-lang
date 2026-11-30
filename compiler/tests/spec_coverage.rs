//! Every rule of SPEC.md has a test.
//!
//! The rules of sections 3 to 21 carry anchors, HTML comments that do not show when the
//! document is rendered: `<!--§6/int-div-->` at the end of a list item, a table row or a
//! paragraph. A table whose header row has an anchor is one rule as a whole (the standard
//! library's tables), so its other rows need none. Every list item, table row and paragraph
//! of those sections has an anchor, or `<!--info-->` when it states no rule (an introduction,
//! an example's caption). The productions of the grammar in section 23 are rules too, named
//! `§23/production`. Section 22 is a draft and is left out.
//!
//! A test covers a rule when it names its anchor: anywhere in a file under `compiler/tests/`
//! (a comment in a `.uni` or `.rs` file), or in `compiler/tests/conformance/other_tests.txt`,
//! which points at tests that are elsewhere: examples, `uni explain` entries (each entry's wrong
//! program must fail with its code and its right one compile), and `bench/run.py`.
//!
//! The test fails when a rule has no test, when an anchor is used twice or is in the wrong
//! section, when a test names an anchor SPEC.md does not have, or when a list item, row or
//! paragraph has no anchor. `UNI_SPEC_COVERAGE=1 cargo test --release --test spec_coverage --
//! --nocapture` prints every rule with its tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

#[derive(Debug)]
struct Rule {
    id: String,
    line: usize,
}

/// The number of a heading such as `## 10. Memory [core]` or `### 10.3 Views`.
fn heading_number(line: &str) -> Option<String> {
    let rest = line.trim_start_matches('#').trim_start();
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let num = num.trim_end_matches('.').to_string();
    if num.is_empty() {
        None
    } else {
        Some(num)
    }
}

fn top_section(num: &str) -> u32 {
    num.split('.').next().unwrap().parse().unwrap()
}

fn anchors_in(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(at) = rest.find("<!--§") {
        let after = &rest[at + 4 + '§'.len_utf8()..];
        let end = after.find("-->").expect("an anchor ends with -->");
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

/// What SPEC.md holds: its rules, and the blocks of text in sections 3 to 21 that have no
/// anchor.
fn spec_rules(spec: &str) -> (Vec<Rule>, Vec<String>) {
    let mut rules = vec![];
    let mut problems = vec![];
    let mut section = String::new();
    let mut fence = false;
    let lines: Vec<&str> = spec.lines().collect();
    // The current block: its first line and its text.
    let mut block: Option<(usize, String, &'static str)> = None;
    let mut table_anchored = false;
    let in_scope = |s: &str| !s.is_empty() && matches!(top_section(s), 3..=21) && top_section(s) != 22;
    let finish = |block: &mut Option<(usize, String, &'static str)>, section: &str, problems: &mut Vec<String>, table_anchored: bool| {
        if let Some((line, text, kind)) = block.take() {
            if in_scope(section) && anchors_in(&text).is_empty() && !text.contains("<!--info-->") && !(kind == "row" && table_anchored) {
                problems.push(format!("SPEC.md:{}: a {} in section {} has no anchor: {}", line, kind, section, text.lines().next().unwrap_or("").trim()));
            }
        }
    };
    for (i, raw) in lines.iter().enumerate() {
        let n = i + 1;
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            // The grammar's productions.
            if section == "23" {
                if let Some((name, _)) = line.split_once('=') {
                    let name = name.trim();
                    if !name.is_empty() && !line.starts_with(' ') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        rules.push(Rule { id: format!("23/{}", name), line: n });
                    }
                }
            }
            continue;
        }
        if line.starts_with('#') {
            finish(&mut block, &section, &mut problems, table_anchored);
            if let Some(num) = heading_number(line) {
                section = num;
            }
            continue;
        }
        for id in anchors_in(line) {
            let anchor_section = id.split('/').next().unwrap().to_string();
            if anchor_section != section {
                problems.push(format!("SPEC.md:{}: the anchor §{} is in section {}", n, id, section));
            }
            rules.push(Rule { id, line: n });
        }
        if trimmed.is_empty() {
            finish(&mut block, &section, &mut problems, table_anchored);
            continue;
        }
        let is_item = trimmed.starts_with("- ") || trimmed.split_once(". ").map(|(d, _)| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())).unwrap_or(false);
        let is_row = trimmed.starts_with('|');
        if is_row {
            finish(&mut block, &section, &mut problems, table_anchored);
            let next_is_rule = lines.get(i + 1).map(|l| l.trim_start().starts_with("|---") || l.trim_start().starts_with("| ---")).unwrap_or(false);
            if next_is_rule {
                // A header row: an anchor here covers the whole table.
                table_anchored = !anchors_in(line).is_empty();
                continue;
            }
            if trimmed.starts_with("|---") || trimmed.starts_with("| ---") {
                continue;
            }
            block = Some((n, line.to_string(), "row"));
            finish(&mut block, &section, &mut problems, table_anchored);
            continue;
        }
        if is_item && !raw.starts_with(' ') {
            finish(&mut block, &section, &mut problems, table_anchored);
            block = Some((n, line.to_string(), "list item"));
            continue;
        }
        match &mut block {
            Some((_, text, _)) => {
                text.push('\n');
                text.push_str(line);
            }
            None => block = Some((n, line.to_string(), "paragraph")),
        }
    }
    finish(&mut block, &section, &mut problems, table_anchored);
    (rules, problems)
}

/// Every file under `dir`, recursively.
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// The anchors each test names: `§6/int-div` and the like.
fn references(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(at) = rest.find('§') {
        let after = &rest[at + '§'.len_utf8()..];
        let id: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-' | '_')).collect();
        let id = id.trim_end_matches(['.', '-', '/']).to_string();
        if id.contains('/') {
            out.push(id);
        }
        rest = after;
    }
    out
}

#[test]
fn every_rule_has_a_test() {
    let root = root();
    let spec = std::fs::read_to_string(root.join("SPEC.md")).unwrap();
    let (rules, mut problems) = spec_rules(&spec);
    let ids: BTreeSet<String> = rules.iter().map(|r| r.id.clone()).collect();
    let mut seen = BTreeSet::new();
    for r in &rules {
        if !seen.insert(r.id.clone()) {
            problems.push(format!("SPEC.md:{}: the anchor §{} is used twice", r.line, r.id));
        }
    }

    // What names each rule.
    let mut tests: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut all = vec![];
    files(&root.join("compiler/tests"), &mut all);
    all.sort();
    let listing = root.join("compiler/tests/conformance/other_tests.txt");
    for path in &all {
        if path == &listing || path.extension().map(|e| e != "uni" && e != "rs").unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().to_string();
        // This file's own documentation names anchors as examples.
        if rel.ends_with("spec_coverage.rs") {
            continue;
        }
        for id in references(&text) {
            if !ids.contains(&id) {
                problems.push(format!("{}: names §{}, which SPEC.md does not have", rel, id));
            }
            tests.entry(id).or_default().insert(rel.clone());
        }
    }
    let explain = std::fs::read_to_string(root.join("compiler/src/explain.rs")).unwrap();
    let listed = std::fs::read_to_string(&listing).unwrap_or_default();
    for (n, line) in listed.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let id = words.next().unwrap().trim_start_matches('§').to_string();
        if !ids.contains(&id) {
            problems.push(format!("other_tests.txt:{}: names §{}, which SPEC.md does not have", n + 1, id));
        }
        for t in words {
            let ok = if let Some(code) = t.strip_prefix("explain:") {
                explain.contains(&format!("e(\"{}\",", code))
            } else {
                root.join(t).exists()
            };
            if !ok {
                problems.push(format!("other_tests.txt:{}: there is no test `{}`", n + 1, t));
            }
            tests.entry(id.clone()).or_default().insert(t.to_string());
        }
    }

    // The report.
    let covered: Vec<&Rule> = rules.iter().filter(|r| tests.contains_key(&r.id)).collect();
    let uncovered: Vec<&Rule> = rules.iter().filter(|r| !tests.contains_key(&r.id)).collect();
    let by_suite = rules.iter().filter(|r| tests.get(&r.id).map(|t| t.iter().any(|f| !f.starts_with("compiler/tests/conformance"))).unwrap_or(false)).count();
    let mut per_section: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for r in &rules {
        let s = top_section(r.id.split('/').next().unwrap());
        let e = per_section.entry(s).or_default();
        e.0 += 1;
        if tests.contains_key(&r.id) {
            e.1 += 1;
        }
    }
    println!("SPEC.md: {} rules, {} with a test ({:.1}%)", rules.len(), covered.len(), 100.0 * covered.len() as f64 / rules.len().max(1) as f64);
    println!("  named by a test outside the conformance suite: {}", by_suite);
    for (s, (n, c)) in &per_section {
        println!("  section {:>2}: {:>3} of {:>3}", s, c, n);
    }
    if std::env::var("UNI_SPEC_COVERAGE").is_ok() {
        for r in &rules {
            let t: Vec<String> = tests.get(&r.id).map(|t| t.iter().cloned().collect()).unwrap_or_default();
            println!("§{}\t{}", r.id, if t.is_empty() { "-".to_string() } else { t.join(" ") });
        }
    }
    for r in &uncovered {
        problems.push(format!("SPEC.md:{}: §{} has no test", r.line, r.id));
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
}
