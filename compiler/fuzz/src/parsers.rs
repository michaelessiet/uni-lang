//! `uni-fuzz parsers`: fuzzing the standard library's parsers of untrusted input.
//!
//! Each file in `compiler/fuzz/targets/` (but `fuzzlib.uni`) is a Uni program that reads
//! inputs on standard input, one per line in hexadecimal, hands each to a parser, and answers
//! `ok` after each. One process takes many inputs. The driver builds every target with
//! AddressSanitizer and UndefinedBehaviorSanitizer, in debug and with `--release`, and feeds
//! it the files in `compiler/fuzz/corpus/TARGET/` and mutations of them. A target that stops
//! without answering (a crash, a sanitizer report, a panic, an allocation too large to make)
//! or takes too long to answer is a failure, kept under `work/parsers/failures/TARGET/`.
//!
//! A target file can start with a line `// fuzz: timeout=SECS` for targets that talk over
//! sockets and need longer per input.

use crate::rng::Rng;
use crate::Args;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Inputs per process before it is restarted, so that leaks show and state does not build up.
const SESSION: usize = 400;
/// The longest a process of one target runs before the next target's turn.
const SESSION_TIME: Duration = Duration::from_secs(30);
/// The largest input a mutation makes, but for the ones that blow up nesting or repeats.
const MAX_LEN: usize = 1 << 16;
const HUGE_LEN: usize = 1 << 20;

const MODES: &[(&str, &[&str])] = &[("debug", &[]), ("release", &["--release"])];

#[derive(Clone)]
struct Target {
    name: String,
    src: PathBuf,
    timeout: Duration,
    corpus: Vec<Vec<u8>>,
    /// Words to insert: from the `// fuzz: dict=` lines of the target, else from the seeds.
    dict: Vec<Vec<u8>>,
}

fn fuzz_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn load_targets(only: &[String]) -> Vec<Target> {
    let dir = fuzz_dir().join("targets");
    let mut out = vec![];
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    names.sort();
    for src in names {
        let Some(stem) = src.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string()) else { continue };
        if src.extension().and_then(|e| e.to_str()) != Some("uni") || stem == "fuzzlib" {
            continue;
        }
        if !only.is_empty() && !only.iter().any(|o| o == &stem) {
            continue;
        }
        let text = std::fs::read_to_string(&src).unwrap_or_default();
        let mut timeout = Duration::from_secs(10);
        let mut dict = vec![];
        for line in text.lines().take_while(|l| l.starts_with("//")) {
            if let Some(rest) = line.strip_prefix("// fuzz:") {
                for item in rest.split_whitespace() {
                    if let Some(t) = item.strip_prefix("timeout=") {
                        timeout = Duration::from_secs(t.parse().unwrap_or(10));
                    }
                }
            }
            if let Some(rest) = line.strip_prefix("// dict:") {
                for w in rest.split_whitespace() {
                    dict.push(unescape(w));
                }
            }
        }
        let corpus = read_corpus(&fuzz_dir().join("corpus").join(&stem));
        out.push(Target { name: stem, src, timeout, corpus, dict });
    }
    out
}

/// `\n`, `\r`, `\t`, `\0`, `\xHH` and `\s` (a space) in dictionary words.
fn unescape(w: &str) -> Vec<u8> {
    let b = w.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'0' => out.push(0),
                b's' => out.push(b' '),
                b'x' if i + 3 < b.len() => {
                    out.push(u8::from_str_radix(&w[i + 2..i + 4], 16).unwrap_or(0));
                    i += 2;
                }
                c => out.push(c),
            }
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn read_corpus(dir: &Path) -> Vec<Vec<u8>> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    files.sort();
    files.iter().filter_map(|f| std::fs::read(f).ok()).collect()
}

// ---------- building ----------

fn build(args: &Args, t: &Target, mode: &(&str, &[&str]), bin_dir: &Path, tmp: &Path) -> Result<PathBuf, String> {
    let exe = bin_dir.join(format!("{}-{}", t.name, mode.0));
    let mut c = Command::new(&args.uni);
    c.arg("build").arg("--sanitize=address,undefined").args(mode.1).arg(&t.src).arg("-o").arg(&exe);
    c.env("TMPDIR", tmp);
    let out = c.output().map_err(|e| format!("cannot run {}: {}", args.uni.display(), e))?;
    if !out.status.success() {
        return Err(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(exe)
}

// ---------- running ----------

/// How one input went.
enum Verdict {
    Ok,
    /// The process stopped or hung on this input: kind, a key that groups the cause, the report.
    Bad(String, String, String),
}

struct Proc {
    child: Child,
    stdin: std::process::ChildStdin,
    lines: mpsc::Receiver<String>,
    stderr: PathBuf,
}

fn spawn(exe: &Path, dir: &Path) -> std::io::Result<Proc> {
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let stderr = dir.join("stderr.txt");
    let mut c = Command::new(exe);
    c.current_dir(dir)
        .env("TMPDIR", &tmp)
        // An allocation larger than 2 GiB fails, so the runtime reports `out of memory`
        // rather than the machine running out.
        .env(
            "ASAN_OPTIONS",
            "detect_leaks=1:halt_on_error=1:allocator_may_return_null=1:max_allocation_size_mb=2048:\
             hard_rss_limit_mb=3072:detect_stack_use_after_return=1:abort_on_error=0",
        )
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .env("LSAN_OPTIONS", "print_suppressions=0")
        .env("NO_COLOR", "1")
        // The clients must talk to the fake servers in the same process, never through a proxy.
        .env_remove("http_proxy")
        .env_remove("HTTP_PROXY")
        .env_remove("https_proxy")
        .env_remove("HTTPS_PROXY")
        .env_remove("all_proxy")
        .env_remove("ALL_PROXY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&stderr)?);
    let mut child = c.spawn()?;
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = BufReader::new(stdout);
        for line in r.lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Ok(Proc { child, stdin, lines: rx, stderr })
}

fn hex_line(data: &[u8]) -> Vec<u8> {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(data.len() * 2 + 1);
    for b in data {
        out.push(D[(b >> 4) as usize]);
        out.push(D[(b & 15) as usize]);
    }
    out.push(b'\n');
    out
}

fn read_text(p: &Path) -> String {
    let mut s = Vec::new();
    if let Ok(mut f) = std::fs::File::open(p) {
        let _ = f.read_to_end(&mut s);
    }
    s.truncate(1 << 16);
    String::from_utf8_lossy(&s).to_string()
}

/// Waits for the process to end, up to `limit`, killing it after that.
fn reap(child: &mut Child, limit: Duration) -> Option<i32> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                use std::os::unix::process::ExitStatusExt;
                return s.code().or_else(|| s.signal().map(|sig| 128 + sig));
            }
            Ok(None) => {}
            Err(_) => return None,
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Numbers and addresses vary from run to run; a key keeps the words.
fn normalize(line: &str) -> String {
    let mut out = String::new();
    let mut last_digit = false;
    for c in line.chars() {
        if c.is_ascii_digit() {
            if !last_digit {
                out.push('N');
            }
            last_digit = true;
        } else {
            last_digit = false;
            out.push(c);
        }
    }
    out.trim().chars().take(160).collect()
}

/// What a report says went wrong, as (kind, key).
fn classify(stderr: &str, code: Option<i32>) -> (String, String) {
    let line = |pat: &str| stderr.lines().find(|l| l.contains(pat)).map(|l| l.to_string());
    // The first frame in the program's own code: Uni line directives name `.uni` files.
    let frame = stderr
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .find(|l| l.contains(".uni:") || l.contains(" in std_") || l.contains(" in uni_"))
        .map(|l| {
            let l = l.trim();
            // `#3 0x5555 in std_json_value /path/x.uni:12:5` -> `std_json_value x.uni`
            let after = l.split(" in ").nth(1).unwrap_or(l);
            let mut words = after.split_whitespace();
            let func = words.next().unwrap_or("");
            let file = words.next().map(|f| f.rsplit('/').next().unwrap_or(f)).unwrap_or("");
            format!(" at {} {}", func, file.split(':').next().unwrap_or(""))
        })
        .unwrap_or_default();
    if let Some(l) = line("ERROR: LeakSanitizer") {
        return ("leak".into(), normalize(&format!("{}{}", l, frame)));
    }
    if let Some(l) = line("ERROR: AddressSanitizer") {
        let l = l.split(" on address").next().unwrap_or(&l).to_string();
        return ("sanitizer".into(), normalize(&format!("{}{}", l, frame)));
    }
    if let Some(l) = line("runtime error:") {
        let msg = l.split("runtime error:").nth(1).unwrap_or("").to_string();
        let at = l.split(": runtime error").next().unwrap_or("");
        let at = at.rsplit('/').next().unwrap_or(at).split(':').next().unwrap_or("");
        return ("ubsan".into(), normalize(&format!("{} in {}", msg, at)));
    }
    if line("out of memory").is_some() || line("allocation-size-too-big").is_some() || line("rss-limit").is_some() {
        return ("memory".into(), normalize(line("panic").as_deref().unwrap_or("out of memory")));
    }
    if let Some(l) = line("FUZZ:") {
        return ("check".into(), normalize(l.split("FUZZ:").nth(1).unwrap_or(&l)));
    }
    if let Some(l) = line("panic") {
        // The panic's message and, on the next lines, where it was.
        let mut key = l.clone();
        if let Some(at) = stderr.lines().skip_while(|x| *x != l).skip(1).find(|x| x.contains(".uni:")) {
            let at = at.trim();
            key = format!("{} {}", key, at.rsplit('/').next().unwrap_or(at));
        }
        return ("panic".into(), normalize(&key));
    }
    let first = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
    ("crash".into(), normalize(&format!("exit {:?} {}", code, first)))
}

impl Proc {
    fn feed(&mut self, data: &[u8], limit: Duration) -> Verdict {
        let line = hex_line(data);
        let wrote = self.stdin.write_all(&line).and_then(|_| self.stdin.flush());
        let start = Instant::now();
        if wrote.is_ok() {
            loop {
                let left = limit.saturating_sub(start.elapsed());
                match self.lines.recv_timeout(left) {
                    Ok(l) if l == "ok" => return Verdict::Ok,
                    Ok(_) => continue,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let _ = self.child.kill();
                        let _ = self.child.wait();
                        let msg = format!("no answer in {:?}\n{}", limit, read_text(&self.stderr));
                        return Verdict::Bad("timeout".into(), "timeout".into(), msg);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        let code = reap(&mut self.child, Duration::from_secs(10));
        let err = read_text(&self.stderr);
        let (kind, key) = classify(&err, code);
        Verdict::Bad(kind, key, format!("exit: {:?}\n{}", code, err))
    }

    /// Ends the process after its inputs; a leak report at exit is a failure.
    fn finish(mut self) -> Option<(String, String, String)> {
        drop(self.stdin);
        let code = reap(&mut self.child, Duration::from_secs(20));
        let err = read_text(&self.stderr);
        if code == Some(0) {
            return None;
        }
        let (kind, key) = classify(&err, code);
        Some((kind, key, format!("exit at the end of input: {:?}\n{}", code, err)))
    }
}

// ---------- mutating ----------

const INTERESTING8: &[u8] = &[0, 1, 0x7f, 0x80, 0xff, b'\n', b'\r', b'"', b'\\', b'{', b'}', b'[', b']', b'%', b'$', b'*', b'(', b')', b'.', b'0', b'9', b'-', b':', b';', b'=', b'&', b'?', b'+', b'|', b',', b' '];

const NUMBERS: &[&str] = &[
    "0", "-1", "1", "-0", "127", "128", "255", "256", "32767", "32768", "65535", "65536", "2147483647",
    "2147483648", "-2147483648", "-2147483649", "4294967295", "4294967296", "9007199254740993",
    "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809",
    "18446744073709551615", "18446744073709551616", "99999999999999999999999999999", "1e308", "1e309",
    "-1e400", "4611686018427387904", "0x7fffffff", "ffffffffffffffff", "7fffffffffffffff",
    "00000000000000000000000000001", "1.7976931348623157e308", "5e-324", "NaN", "inf", "-inf",
];

const UTF8_BAD: &[&[u8]] = &[
    &[0x80], &[0xbf], &[0xc0, 0x80], &[0xc1, 0xbf], &[0xc3], &[0xe2, 0x82], &[0xed, 0xa0, 0x80], &[0xef, 0xbf, 0xbf],
    &[0xf0, 0x9f, 0x98], &[0xf4, 0x90, 0x80, 0x80], &[0xf5], &[0xff], &[0xfe], &[0xe0, 0x80, 0xaf],
    &[0xf0, 0x80, 0x80, 0xaf], &[0xc3, 0xa9], &[0xf0, 0x9f, 0x98, 0x80],
];

fn boundary_u64(rng: &mut Rng) -> u64 {
    let base: u64 = *rng.pick(&[
        0,
        1,
        0x7f,
        0x80,
        0xff,
        0x7fff,
        0x8000,
        0xffff,
        0x7fff_ffff,
        0x8000_0000,
        0xffff_ffff,
        0x1_0000_0000,
        0x7fff_ffff_ffff_ffff,
        0x8000_0000_0000_0000,
        u64::MAX,
        1 << 62,
        1 << 40,
        1 << 24,
        1 << 20,
    ]);
    match rng.below(4) {
        0 => base.wrapping_add(1),
        1 => base.wrapping_sub(1),
        _ => base,
    }
}

fn random_range(rng: &mut Rng, len: usize) -> (usize, usize) {
    if len == 0 {
        return (0, 0);
    }
    let a = rng.below(len as u64) as usize;
    let max = (len - a).min(if rng.pct(80) { 16 } else { len });
    let n = 1 + rng.below(max as u64) as usize;
    (a, (a + n).min(len))
}

/// Where the decimal numbers are in `data`, as (start, end).
fn numbers_in(data: &[u8]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < data.len() {
        if data[i].is_ascii_digit() {
            let s = if i > 0 && data[i - 1] == b'-' { i - 1 } else { i };
            while i < data.len() && data[i].is_ascii_digit() {
                i += 1;
            }
            out.push((s, i));
        } else {
            i += 1;
        }
    }
    out
}

fn mutate_once(rng: &mut Rng, d: &mut Vec<u8>, t: &Target) {
    let len = d.len();
    match rng.below(15) {
        // A bit flip.
        0 if len > 0 => {
            let i = rng.below(len as u64) as usize;
            d[i] ^= 1 << rng.below(8);
        }
        // A byte set to something interesting, or to anything.
        1 if len > 0 => {
            let i = rng.below(len as u64) as usize;
            d[i] = if rng.pct(70) { *rng.pick(INTERESTING8) } else { rng.below(256) as u8 };
        }
        // Bytes inserted.
        2 => {
            let at = rng.below(len as u64 + 1) as usize;
            let n = 1 + rng.below(8) as usize;
            let ins: Vec<u8> = (0..n).map(|_| if rng.pct(50) { *rng.pick(INTERESTING8) } else { rng.below(256) as u8 }).collect();
            d.splice(at..at, ins);
        }
        // A range deleted.
        3 if len > 0 => {
            let (a, b) = random_range(rng, len);
            d.drain(a..b);
        }
        // Truncated.
        4 if len > 0 => {
            d.truncate(rng.below(len as u64) as usize);
        }
        // A range repeated: long runs and deep nesting.
        5 if len > 0 => {
            let (a, b) = random_range(rng, len);
            let chunk = d[a..b].to_vec();
            let times = if rng.pct(20) { (HUGE_LEN / chunk.len().max(1)).min(100_000) } else { {
                let m = if rng.pct(50) { 4 } else { 2000 };
                1 + rng.below(m) as usize
            } };
            let mut ins = Vec::with_capacity(chunk.len() * times);
            for _ in 0..times {
                ins.extend_from_slice(&chunk);
            }
            d.splice(b..b, ins);
        }
        // Spliced with another corpus input.
        6 if !t.corpus.is_empty() => {
            let other = rng.pick(&t.corpus);
            let (a, b) = random_range(rng, other.len());
            let piece = other[a..b].to_vec();
            let at = rng.below(len as u64 + 1) as usize;
            if rng.pct(50) {
                d.truncate(at);
                d.extend_from_slice(&other[a..]);
            } else {
                d.splice(at..at, piece);
            }
        }
        // A decimal number replaced by a boundary one.
        7 => {
            let nums = numbers_in(d);
            let with = rng.pick(NUMBERS).as_bytes().to_vec();
            if nums.is_empty() {
                let at = rng.below(len as u64 + 1) as usize;
                d.splice(at..at, with);
            } else {
                let (a, b) = *rng.pick(&nums);
                d.splice(a..b, with);
            }
        }
        // A binary integer overwritten: lengths, counts and sizes in binary protocols.
        8 if len > 0 => {
            let width = *rng.pick(&[1usize, 2, 4, 4, 4, 8]);
            let v = boundary_u64(rng);
            let bytes: Vec<u8> = if rng.pct(50) { v.to_le_bytes()[..width].to_vec() } else { v.to_be_bytes()[8 - width..].to_vec() };
            let at = rng.below(len as u64) as usize;
            for (k, b) in bytes.into_iter().enumerate() {
                if at + k < d.len() {
                    d[at + k] = b;
                }
            }
        }
        // Bytes that are not UTF-8, or are at its edges.
        9 => {
            let at = rng.below(len as u64 + 1) as usize;
            d.splice(at..at, rng.pick(UTF8_BAD).to_vec());
        }
        // A dictionary word, or a piece of a seed, inserted or written over.
        10 | 11 => {
            let word = if !t.dict.is_empty() && rng.pct(60) {
                rng.pick(&t.dict).clone()
            } else if !t.corpus.is_empty() {
                let other = rng.pick(&t.corpus);
                let (a, b) = random_range(rng, other.len());
                other[a..b].to_vec()
            } else {
                vec![]
            };
            let at = rng.below(len as u64 + 1) as usize;
            if rng.pct(50) || at + word.len() > len {
                d.splice(at..at, word);
            } else {
                d[at..at + word.len()].copy_from_slice(&word);
            }
        }
        // A range copied elsewhere.
        12 if len > 0 => {
            let (a, b) = random_range(rng, len);
            let chunk = d[a..b].to_vec();
            let at = rng.below(len as u64 + 1) as usize;
            d.splice(at..at, chunk);
        }
        // Two ranges swapped in order (shuffles fields and messages).
        13 if len > 2 => {
            let (a, b) = random_range(rng, len);
            let chunk: Vec<u8> = d.drain(a..b).collect();
            let at = rng.below(d.len() as u64 + 1) as usize;
            d.splice(at..at, chunk);
        }
        // Deep nesting: an opening byte repeated many times.
        14 => {
            let open = *rng.pick(&[b'[', b'{', b'(', b'*', b'<', b'\\', b'|']);
            let at = rng.below(len as u64 + 1) as usize;
            let n = *rng.pick(&[100usize, 600, 5000, 100_000]);
            d.splice(at..at, std::iter::repeat(open).take(n));
        }
        _ => {}
    }
}

fn mutate(rng: &mut Rng, base: &[u8], t: &Target) -> Vec<u8> {
    let mut d = base.to_vec();
    let m = if rng.pct(70) { 3 } else { 12 };
    let n = 1 + rng.below(m);
    for _ in 0..n {
        mutate_once(rng, &mut d, t);
        if d.len() > HUGE_LEN {
            d.truncate(HUGE_LEN);
        }
    }
    if d.len() > MAX_LEN && rng.pct(70) {
        d.truncate(MAX_LEN);
    }
    d
}

// ---------- the run ----------

#[derive(Default)]
struct Stats {
    inputs: AtomicU64,
    processes: AtomicU64,
    /// Inputs and time by target.
    by_target: Mutex<BTreeMap<String, (u64, Duration)>>,
}

struct Found {
    kind: String,
    target: String,
    mode: String,
    key: String,
    file: PathBuf,
}

fn save_failure(out: &Path, t: &Target, mode: &str, kind: &str, key: &str, report: &str, input: &[u8], seen: &Mutex<BTreeMap<String, Found>>) -> bool {
    let sig = format!("{} {} {}", t.name, kind, key);
    let mut s = seen.lock().unwrap();
    if s.contains_key(&sig) {
        return false;
    }
    let dir = out.join("failures").join(&t.name);
    let _ = std::fs::create_dir_all(&dir);
    let n = s.len();
    let file = dir.join(format!("{}-{}-{}.bin", kind, mode, n));
    let _ = std::fs::write(&file, input);
    let _ = std::fs::write(file.with_extension("txt"), format!("{} [{}] {}\n\n{}", kind, mode, key, report));
    eprintln!("  {} [{} {}] {}\n    {}", kind, t.name, mode, key, file.display());
    s.insert(sig, Found { kind: kind.into(), target: t.name.clone(), mode: mode.into(), key: key.into(), file });
    true
}

/// Runs `inputs` through one process of `exe`; restarts it after each failure. Returns how
/// many failures were new.
fn session(
    exe: &Path,
    dir: &Path,
    t: &Target,
    mode: &str,
    inputs: &mut dyn Iterator<Item = Vec<u8>>,
    out: &Path,
    seen: &Mutex<BTreeMap<String, Found>>,
    stats: &Stats,
    stop: &AtomicBool,
) -> usize {
    let mut new = 0;
    let mut proc: Option<Proc> = None;
    let mut fed: Vec<Vec<u8>> = vec![];
    for input in inputs {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if proc.is_none() {
            match spawn(exe, dir) {
                Ok(p) => proc = Some(p),
                Err(e) => {
                    eprintln!("cannot start {}: {}", exe.display(), e);
                    return new;
                }
            }
            stats.processes.fetch_add(1, Ordering::Relaxed);
            fed.clear();
        }
        stats.inputs.fetch_add(1, Ordering::Relaxed);
        let p = proc.as_mut().unwrap();
        let began = Instant::now();
        let verdict = p.feed(&input, t.timeout);
        {
            let mut by = stats.by_target.lock().unwrap();
            let e = by.entry(t.name.clone()).or_insert((0, Duration::ZERO));
            e.0 += 1;
            e.1 += began.elapsed();
        }
        match verdict {
            Verdict::Ok => fed.push(input),
            Verdict::Bad(mut kind, mut key, mut report) => {
                proc = None;
                if kind == "timeout" {
                    // A machine busy with other work can be slow: alone and with more time, an
                    // input that finishes is only slow, one that does not is a hang.
                    if let Ok(mut p) = spawn(exe, dir) {
                        let start = Instant::now();
                        match p.feed(&input, t.timeout * 6) {
                            Verdict::Ok => {
                                let _ = p.finish();
                                kind = "slow".into();
                                key = "slow".into();
                                report = format!("took {:?} alone\n", start.elapsed());
                            }
                            Verdict::Bad(k2, key2, r2) => {
                                if k2 != "timeout" {
                                    (kind, key, report) = (k2, key2, r2);
                                }
                            }
                        }
                    }
                }
                if save_failure(out, t, mode, &kind, &key, &report, &input, seen) {
                    new += 1;
                }
            }
        }
        if fed.len() >= SESSION {
            if let Some((kind, key, report)) = proc.take().unwrap().finish() {
                let culprit = find_leaker(exe, dir, t, &fed).unwrap_or_else(|| fed.concat());
                if save_failure(out, t, mode, &kind, &key, &report, &culprit, seen) {
                    new += 1;
                }
            }
        }
    }
    if let Some(p) = proc {
        if let Some((kind, key, report)) = p.finish() {
            let culprit = find_leaker(exe, dir, t, &fed).unwrap_or_else(|| fed.concat());
            if save_failure(out, t, mode, &kind, &key, &report, &culprit, seen) {
                new += 1;
            }
        }
    }
    new
}

/// The input of a session that, alone, makes the process fail at exit (a leak).
fn find_leaker(exe: &Path, dir: &Path, t: &Target, fed: &[Vec<u8>]) -> Option<Vec<u8>> {
    for input in fed.iter().take(SESSION) {
        let mut p = spawn(exe, dir).ok()?;
        if let Verdict::Ok = p.feed(input, t.timeout) {
            if p.finish().is_some() {
                return Some(input.clone());
            }
        }
    }
    None
}

pub fn run(args: &Args, replay_only: bool) -> i32 {
    let only: Vec<String> = args.rest.iter().flat_map(|s| s.split(',').map(|x| x.to_string())).collect();
    let targets = load_targets(&only);
    if targets.is_empty() {
        eprintln!("no targets");
        return 2;
    }
    let out = args.out.join("parsers");
    let bin_dir = out.join("bin");
    let _ = std::fs::create_dir_all(&bin_dir);
    let start = Instant::now();

    // Build every target in each mode, a few at a time.
    let mut jobs: Vec<(Target, (&'static str, &'static [&'static str]))> = vec![];
    for t in &targets {
        for m in MODES {
            if args.parser_modes.is_empty() || args.parser_modes.iter().any(|x| x == m.0) {
                jobs.push((t.clone(), *m));
            }
        }
    }
    eprintln!("building {} targets ({} builds)", targets.len(), jobs.len());
    let built: Arc<Mutex<Vec<(Target, &'static str, PathBuf)>>> = Arc::new(Mutex::new(vec![]));
    let failed = Arc::new(AtomicBool::new(false));
    {
        let queue = Arc::new(Mutex::new(jobs.clone()));
        let mut hs = vec![];
        for w in 0..args.jobs.max(1) {
            let queue = queue.clone();
            let built = built.clone();
            let failed = failed.clone();
            let bin_dir = bin_dir.clone();
            let tmp = out.join(format!("tmp-build-{}", w));
            let _ = std::fs::create_dir_all(&tmp);
            let uni = args.uni.clone();
            hs.push(std::thread::spawn(move || {
                let args = Args::with_uni(uni);
                loop {
                    let Some((t, m)) = queue.lock().unwrap().pop() else { break };
                    match build(&args, &t, &m, &bin_dir, &tmp) {
                        Ok(exe) => built.lock().unwrap().push((t, m.0, exe)),
                        Err(e) => {
                            eprintln!("cannot build {} [{}]:\n{}", t.name, m.0, e);
                            failed.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }));
        }
        for h in hs {
            let _ = h.join();
        }
    }
    if failed.load(Ordering::Relaxed) {
        return 1;
    }
    let mut built = Arc::try_unwrap(built).ok().unwrap().into_inner().unwrap();
    built.sort_by(|a, b| (&a.0.name, a.1).cmp(&(&b.0.name, b.1)));
    eprintln!("built in {:.0?}", start.elapsed());

    let seen: Arc<Mutex<BTreeMap<String, Found>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let stats = Arc::new(Stats::default());
    let stop = Arc::new(AtomicBool::new(false));

    // Replay: every corpus input through every build.
    {
        let queue = Arc::new(Mutex::new(built.clone()));
        let mut hs = vec![];
        for w in 0..args.jobs.max(1) {
            let queue = queue.clone();
            let (seen, stats, stop, out) = (seen.clone(), stats.clone(), stop.clone(), out.clone());
            hs.push(std::thread::spawn(move || {
                let dir = out.join(format!("w{}", w));
                let _ = std::fs::create_dir_all(&dir);
                loop {
                    let Some((t, mode, exe)) = queue.lock().unwrap().pop() else { break };
                    let mut it = t.corpus.clone().into_iter();
                    session(&exe, &dir, &t, mode, &mut it, &out, &seen, &stats, &stop);
                }
            }));
        }
        for h in hs {
            let _ = h.join();
        }
        eprintln!(
            "replayed the corpus: {} inputs, {} kinds of failure, {:.0?}",
            stats.inputs.load(Ordering::Relaxed),
            seen.lock().unwrap().len(),
            start.elapsed()
        );
    }

    if !replay_only {
        let limit = args.time.unwrap_or(Duration::from_secs(60));
        let fuzz_start = Instant::now();
        let base_seed = args.seeds.map(|s| s.0).unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
        });
        eprintln!("fuzzing for {:?} with seed {}", limit, base_seed);
        let next = Arc::new(AtomicU64::new(0));
        let built = Arc::new(built);
        let mut hs = vec![];
        for w in 0..args.jobs.max(1) {
            let (seen, stats, stop, out, built, next) = (seen.clone(), stats.clone(), stop.clone(), out.clone(), built.clone(), next.clone());
            hs.push(std::thread::spawn(move || {
                let dir = out.join(format!("w{}", w));
                let _ = std::fs::create_dir_all(&dir);
                while fuzz_start.elapsed() < limit {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let (t, mode, exe) = &built[(k % built.len() as u64) as usize];
                    let mut rng = Rng::new(base_seed.wrapping_add(k.wrapping_mul(0x1000_0001)));
                    let t2 = t.clone();
                    // Each session mutates seeds and, now and then, its own recent mutants.
                    let mut recent: Vec<Vec<u8>> = vec![];
                    let mut count = 0;
                    // A slow target gets as much time as a fast one, not as many inputs.
                    let session_start = Instant::now();
                    let mut it = std::iter::from_fn(|| {
                        if count >= SESSION || fuzz_start.elapsed() >= limit || session_start.elapsed() > SESSION_TIME {
                            return None;
                        }
                        count += 1;
                        let base = if !recent.is_empty() && rng.pct(30) {
                            rng.pick(&recent).clone()
                        } else if t2.corpus.is_empty() {
                            vec![]
                        } else {
                            rng.pick(&t2.corpus).clone()
                        };
                        let m = mutate(&mut rng, &base, &t2);
                        if m.len() < 4096 {
                            if recent.len() >= 32 {
                                let i = rng.below(32) as usize;
                                recent[i] = m.clone();
                            } else {
                                recent.push(m.clone());
                            }
                        }
                        Some(m)
                    });
                    session(exe, &dir, t, mode, &mut it, &out, &seen, &stats, &stop);
                }
            }));
        }
        for h in hs {
            let _ = h.join();
        }
    }

    let seen = seen.lock().unwrap();
    eprintln!(
        "{} inputs in {} processes, {} kinds of failure, {:.0?}",
        stats.inputs.load(Ordering::Relaxed),
        stats.processes.load(Ordering::Relaxed),
        seen.len(),
        start.elapsed()
    );
    for (name, (n, time)) in stats.by_target.lock().unwrap().iter() {
        eprintln!("  {:<12} {:>8} inputs, {:>7.1} per second", name, n, *n as f64 / time.as_secs_f64().max(0.001));
    }
    for f in seen.values() {
        eprintln!("  {} [{} {}] {}\n    {}", f.kind, f.target, f.mode, f.key, f.file.display());
    }
    // Slowness is reported but, depending on the machine, does not fail the run.
    if seen.values().all(|f| f.kind == "slow") {
        0
    } else {
        1
    }
}

/// Runs one input file through a target's builds and prints what happened.
pub fn one(args: &Args) -> i32 {
    let (Some(target), Some(file)) = (args.rest.first(), args.rest.get(1)) else {
        eprintln!("usage: uni-fuzz parser-one TARGET FILE");
        return 2;
    };
    let targets = load_targets(&[target.clone()]);
    let Some(t) = targets.first() else {
        eprintln!("no target {}", target);
        return 2;
    };
    let input = match std::fs::read(file) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("cannot read {}: {}", file, e);
            return 2;
        }
    };
    let out = args.out.join("parsers");
    let bin_dir = out.join("bin");
    let dir = out.join("one");
    let _ = std::fs::create_dir_all(&bin_dir);
    let _ = std::fs::create_dir_all(dir.join("tmp"));
    let mut code = 0;
    for m in MODES {
        if !args.parser_modes.is_empty() && !args.parser_modes.iter().any(|x| x == m.0) {
            continue;
        }
        let exe = match build(args, t, m, &bin_dir, &dir.join("tmp")) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        let mut p = match spawn(&exe, &dir) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        };
        match p.feed(&input, t.timeout) {
            Verdict::Ok => match p.finish() {
                None => println!("[{}] ok", m.0),
                Some((kind, key, report)) => {
                    println!("[{}] {} {}\n{}", m.0, kind, key, report);
                    code = 1;
                }
            },
            Verdict::Bad(kind, key, report) => {
                println!("[{}] {} {}\n{}", m.0, kind, key, report);
                code = 1;
            }
        }
    }
    code
}
