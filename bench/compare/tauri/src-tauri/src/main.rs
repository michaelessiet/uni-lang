// The benchmark app in Tauri 2: the shared web app (bench/compare/web/src) in one window. The
// mode and options come from the environment (SPEC.md) and reach the page in an
// initialization script, with `window.bench`, the page's way to the native side.
use std::io::Write;

/// Milliseconds since this process started: the kernel's start time (/proc/self/stat, in
/// clock ticks since boot) against CLOCK_BOOTTIME.
fn since_start_ms() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let rest = &stat[stat.rfind(')').map_or(0, |i| i + 2)..];
    let ticks: f64 = rest.split(' ').nth(19).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
    (ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9 - ticks / hz) * 1000.0
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

#[tauri::command]
fn first_frame() {
    say(&format!("FIRST_FRAME\nBENCH first_frame_ms={:.1}", since_start_ms()));
}

#[tauri::command]
fn print(line: String) {
    say(&line);
}

#[tauri::command]
fn read_doc() -> Result<String, String> {
    std::fs::read_to_string(std::env::var("BENCH_DOC").unwrap_or_default()).map_err(|e| e.to_string())
}

fn main() {
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let script = format!(
        "window.bench = {{ config: {{ mode: {:?}, balls: {:?}, open: {} }}, \
         firstFrame: () => window.__TAURI_INTERNALS__.invoke('first_frame'), \
         print: (line) => window.__TAURI_INTERNALS__.invoke('print', {{ line }}), \
         readDoc: () => window.__TAURI_INTERNALS__.invoke('read_doc') }};",
        if env("BENCH_MODE").is_empty() { "list".to_string() } else { env("BENCH_MODE") },
        env("BENCH_BALLS"),
        env("BENCH_OPEN") == "1"
    );
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![first_frame, print, read_doc])
        .setup(move |app| {
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("List")
                .inner_size(400.0, 700.0)
                .initialization_script(&script)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
