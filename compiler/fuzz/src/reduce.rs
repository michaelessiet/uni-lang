//! The reducer: delta debugging over lines and blocks, then over parenthesized expressions,
//! keeping only changes after which the program still fails the same way.

use crate::harness::{self, Build, Ctx, Failure};
use crate::Args;
use std::path::Path;

/// The builds a failure needs to show itself.
fn builds_for(f: &Failure) -> Vec<Build> {
    let find = |n: &str| harness::BUILDS.iter().find(|b| b.name == n).cloned();
    let mut out = vec![];
    if f.kind == "mismatch" {
        // The reference is the first build that ran without trapping: debug.
        let reference = f.key.trim_start_matches("output differs from ").to_string();
        out.extend(find(&reference));
    }
    out.extend(find(&f.build));
    out
}

/// The failures of a program, for the steps `f` needs (all of them when `f` is `None`).
fn failures(ctx: &Ctx, file: &Path, want: Option<&Failure>, args: &Args) -> Vec<Failure> {
    match harness::check(ctx, file) {
        Err(f) => return vec![f],
        Ok(()) => {}
    }
    let bs = match want {
        Some(w) if w.build == "check" => return vec![],
        Some(w) if w.build == "fmt" => return harness::fmt_check(ctx, file).into_iter().collect(),
        Some(w) => builds_for(w),
        None => harness::builds(args.quick, args.sanitize),
    };
    let mut fs = harness::differential(ctx, file, &bs);
    if want.is_none() {
        fs.extend(harness::fmt_check(ctx, file));
    }
    fs
}

pub fn run(args: &Args, file: &Path) -> i32 {
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {}: {}", file.display(), e);
            return 2;
        }
    };
    let dir = args.out.join(format!("reduce-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let ctx = Ctx { uni: args.uni.clone(), dir: dir.clone(), cache: args.out.join("cache") };
    let cand = dir.join("cand.uni");
    std::fs::write(&cand, &src).unwrap();
    let all = failures(&ctx, &cand, None, args);
    let target = match &args.kind {
        Some(k) => all.iter().find(|f| f.signature().contains(k.as_str())).cloned(),
        None => all.first().cloned(),
    };
    let Some(target) = target else {
        eprintln!("the program does not fail{}", args.kind.as_ref().map(|k| format!(" with `{}`", k)).unwrap_or_default());
        for f in &all {
            eprintln!("  it fails with: {}", f.signature());
        }
        let _ = std::fs::remove_dir_all(&dir);
        return 2;
    };
    eprintln!("keeping: {}", target.signature());
    let sig = target.signature();
    let tries = std::cell::Cell::new(0u64);
    let mut test = |text: &str| -> bool {
        tries.set(tries.get() + 1);
        std::fs::write(&cand, text).unwrap();
        failures(&ctx, &cand, Some(&target), args).iter().any(|f| f.signature() == sig)
    };
    let mut cur = src.clone();
    loop {
        let before = cur.len();
        cur = lines_pass(&cur, &mut test);
        cur = blocks_pass(&cur, &mut test);
        cur = unwrap_pass(&cur, &mut test);
        cur = parens_pass(&cur, &mut test);
        eprintln!("{} lines, {} bytes, {} tries", cur.lines().count(), cur.len(), tries.get());
        if cur.len() >= before {
            break;
        }
    }
    // In the `uni fmt` layout, if it still fails so.
    let fmt_file = dir.join("fmt.uni");
    std::fs::write(&fmt_file, &cur).unwrap();
    let mut c = ctx.uni();
    c.arg("fmt").arg(&fmt_file);
    let out = harness::run_cmd(c, &dir, std::time::Duration::from_secs(20), None);
    if out.code == Some(0) {
        let f = std::fs::read_to_string(&fmt_file).unwrap_or_default();
        if test(&f) {
            cur = f;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    match &args.output {
        Some(p) => {
            std::fs::write(p, &cur).unwrap();
            eprintln!("wrote {}", p.display());
        }
        None => print!("{}", cur),
    }
    0
}

/// ddmin over lines: remove chunks, halving their size.
fn lines_pass(src: &str, test: &mut dyn FnMut(&str) -> bool) -> String {
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let mut chunk = (lines.len() / 2).max(1);
    loop {
        let mut i = 0;
        while i < lines.len() {
            let end = (i + chunk).min(lines.len());
            let mut cand = lines.clone();
            cand.drain(i..end);
            let text = join(&cand);
            if test(&text) {
                lines = cand;
            } else {
                i += chunk;
            }
        }
        if chunk == 1 {
            break;
        }
        chunk /= 2;
    }
    join(&lines)
}

fn join(lines: &[String]) -> String {
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

/// The line that closes the block opened at the end of line `i`, by indentation.
fn block_end(lines: &[String], i: usize) -> Option<usize> {
    let ind = lines[i].len() - lines[i].trim_start().len();
    for (j, l) in lines.iter().enumerate().skip(i + 1) {
        let lind = l.len() - l.trim_start().len();
        if lind == ind && l.trim_start().starts_with('}') {
            return Some(j);
        }
        if lind < ind && !l.trim().is_empty() {
            return None;
        }
    }
    None
}

/// Remove whole blocks: a line ending in `{` to its closing `}`.
fn blocks_pass(src: &str, test: &mut dyn FnMut(&str) -> bool) -> String {
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_end().ends_with('{') {
            if let Some(j) = block_end(&lines, i) {
                let mut cand = lines.clone();
                // `} else {` keeps the closing line's brace for the part before.
                if lines[j].trim() == "}" || !lines[j].trim().starts_with("} else") {
                    cand.drain(i..=j);
                    if test(&join(&cand)) {
                        lines = cand;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    join(&lines)
}

/// Replace a block by its body: `if c {` ... `}` becomes the lines inside.
fn unwrap_pass(src: &str, test: &mut dyn FnMut(&str) -> bool) -> String {
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        if lines[i].trim_end().ends_with('{') && (t.starts_with("if ") || t.starts_with("for ") || t.starts_with("while ") || t.starts_with("rep(")) {
            if let Some(j) = block_end(&lines, i) {
                if lines[j].trim() == "}" {
                    let mut cand = lines.clone();
                    cand.remove(j);
                    cand.remove(i);
                    for l in cand.iter_mut().take(j - 1).skip(i) {
                        if l.starts_with("    ") {
                            l.drain(..4);
                        }
                    }
                    if test(&join(&cand)) {
                        lines = cand;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    join(&lines)
}

/// Replace a parenthesized expression by a simple value or by one of its operands.
fn parens_pass(src: &str, test: &mut dyn FnMut(&str) -> bool) -> String {
    let mut cur = src.to_string();
    let mut pos = 0;
    while let Some(off) = cur[pos..].find('(') {
        let start = pos + off;
        let Some(end) = matching(&cur, start) else {
            pos = start + 1;
            continue;
        };
        let inner = cur[start + 1..end].to_string();
        let mut done = false;
        let mut cands: Vec<String> = vec!["0".into(), "1".into(), "true".into(), "false".into(), "\"\"".into()];
        // Each operand of a binary expression inside.
        for op in [" +% ", " -% ", " *% ", " & ", " | ", " ^ ", " && ", " || ", " + ", " - ", " * ", " == ", " < "] {
            if let Some((a, b)) = split_top(&inner, op) {
                cands.push(a);
                cands.push(b);
            }
        }
        // The part before the parentheses is a call: keep only the first argument.
        for c in cands {
            if c == inner {
                continue;
            }
            let text = format!("{}{}{}", &cur[..start], wrap(&c), &cur[end + 1..]);
            if text.len() < cur.len() && test(&text) {
                cur = text;
                done = true;
                break;
            }
        }
        if !done {
            pos = start + 1;
        }
    }
    cur
}

fn wrap(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '"') {
        s.to_string()
    } else {
        format!("({})", s)
    }
}

fn matching(s: &str, start: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0;
    let mut in_str = false;
    let mut i = start;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            return None;
        }
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Splits at the first `op` outside parentheses, brackets, braces and strings.
fn split_top(s: &str, op: &str) -> Option<(String, String)> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                _ => {
                    if depth == 0 && s[i..].starts_with(op) {
                        return Some((s[..i].to_string(), s[i + op.len()..].to_string()));
                    }
                }
            }
        }
        i += 1;
    }
    None
}
