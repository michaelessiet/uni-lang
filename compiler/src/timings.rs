//! `UNI_TIMINGS=1`: how long each phase of a command took, and the compiler's peak memory,
//! on standard error when it ends. For measuring the compiler (docs/compile-performance.md).
//!
//! A phase can run several times (lexing runs once per file): its times are added up. The
//! phases are printed in the order they first ran.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static PHASES: Mutex<Vec<(&'static str, Duration, u32)>> = Mutex::new(vec![]);
static START: OnceLock<Instant> = OnceLock::new();

/// Marks the start of the command, which `report` counts the whole time from.
pub fn start() {
    START.get_or_init(Instant::now);
}

/// Whether `UNI_TIMINGS` is set to something other than `0`.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("UNI_TIMINGS").map(|v| !v.is_empty() && v != "0").unwrap_or(false))
}

/// Adds `d` to the time of `phase`.
pub fn add(phase: &'static str, d: Duration) {
    if !enabled() {
        return;
    }
    let mut p = PHASES.lock().unwrap();
    match p.iter_mut().find(|e| e.0 == phase) {
        Some(e) => {
            e.1 += d;
            e.2 += 1;
        }
        None => p.push((phase, d, 1)),
    }
}

/// Runs `f`, counting its time to `phase`.
pub fn time<T>(phase: &'static str, f: impl FnOnce() -> T) -> T {
    if !enabled() {
        return f();
    }
    let started = Instant::now();
    let r = f();
    add(phase, started.elapsed());
    r
}

/// The most memory the process has held at once, in bytes: `VmHWM` on Linux, `ru_maxrss`
/// elsewhere.
pub fn peak_rss() -> Option<u64> {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        return Some(kb * 1024);
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Rusage {
            times: [i64; 4],
            maxrss: i64,
            rest: [i64; 13],
        }
        extern "C" {
            fn getrusage(who: i32, usage: *mut Rusage) -> i32;
        }
        let mut u = Rusage { times: [0; 4], maxrss: 0, rest: [0; 13] };
        if unsafe { getrusage(0, &mut u) } == 0 {
            // Bytes on macOS, kilobytes elsewhere.
            return Some(if cfg!(target_os = "macos") { u.maxrss as u64 } else { u.maxrss as u64 * 1024 });
        }
    }
    None
}

/// Prints the phases and the peak memory, when `UNI_TIMINGS` is set.
pub fn report() {
    if !enabled() {
        return;
    }
    let p = PHASES.lock().unwrap();
    let mut out = String::from("timings:\n");
    let mut total = Duration::ZERO;
    for (name, d, n) in p.iter() {
        total += *d;
        let times = if *n > 1 { format!("  ({} times)", n) } else { String::new() };
        out.push_str(&format!("  {:<12} {:>9.1} ms{}\n", name, d.as_secs_f64() * 1000.0, times));
    }
    if let Some(wall) = START.get().map(|s| s.elapsed()) {
        out.push_str(&format!("  {:<12} {:>9.1} ms\n", "other", wall.saturating_sub(total).as_secs_f64() * 1000.0));
        total = wall;
    }
    out.push_str(&format!("  {:<12} {:>9.1} ms\n", "total", total.as_secs_f64() * 1000.0));
    if let Some(rss) = peak_rss() {
        out.push_str(&format!("  {:<12} {:>9.1} MB\n", "peak rss", rss as f64 / 1048576.0));
    }
    eprint!("{}", out);
}
