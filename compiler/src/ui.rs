//! What the command line looks like: colors, symbols, a spinner and status lines.
//!
//! Output for people and output for programs differ only in decoration. On a terminal there
//! are colors, a spinner while the C compiler runs, and summaries; through a pipe or into a
//! file every command prints exactly the plain text the tests and the specification give.
//! `NO_COLOR` removes the colors, and `FORCE_COLOR=1` gives the terminal form anywhere.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Stream {
    Out,
    Err,
}

fn env_on(name: &str) -> bool {
    std::env::var(name).map(|v| !v.is_empty() && v != "0").unwrap_or(false)
}

/// Whether a stream is shown to a person: a terminal, or forced.
pub fn fancy(s: Stream) -> bool {
    if env_on("FORCE_COLOR") || env_on("CLICOLOR_FORCE") {
        return true;
    }
    if std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false) {
        return false;
    }
    match s {
        Stream::Out => std::io::stdout().is_terminal(),
        Stream::Err => std::io::stderr().is_terminal(),
    }
}

/// Colors for one stream; every method gives the text back unchanged when colors are off.
#[derive(Clone, Copy)]
pub struct Paint {
    pub on: bool,
}

impl Paint {
    pub fn of(s: Stream) -> Paint {
        Paint { on: fancy(s) && !env_on("NO_COLOR") }
    }

    fn wrap(&self, code: &str, text: &str) -> String {
        if self.on && !text.is_empty() {
            format!("\x1b[{}m{}\x1b[0m", code, text)
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, t: &str) -> String {
        self.wrap("1", t)
    }
    pub fn dim(&self, t: &str) -> String {
        self.wrap("2", t)
    }
    pub fn red(&self, t: &str) -> String {
        self.wrap("31", t)
    }
    pub fn blue(&self, t: &str) -> String {
        self.wrap("94", t)
    }
    pub fn cyan(&self, t: &str) -> String {
        self.wrap("36", t)
    }
    pub fn bold_red(&self, t: &str) -> String {
        self.wrap("1;31", t)
    }
    pub fn bold_green(&self, t: &str) -> String {
        self.wrap("1;32", t)
    }
    pub fn bold_yellow(&self, t: &str) -> String {
        self.wrap("1;33", t)
    }
    pub fn bold_cyan(&self, t: &str) -> String {
        self.wrap("1;36", t)
    }
}

/// An error from the tool itself, as opposed to one in the program being compiled.
pub fn error(message: &str) {
    let p = Paint::of(Stream::Err);
    if fancy(Stream::Err) {
        eprintln!("{} {}", p.bold_red("error:"), message);
    } else {
        eprintln!("uni: {}", message);
    }
}

/// `✓ message` on standard error, for people only.
/// A warning that the build goes on after, on standard error.
pub fn warning(message: &str) {
    let p = Paint::of(Stream::Err);
    if fancy(Stream::Err) {
        eprintln!("{} {}", p.bold_yellow("warning:"), message);
    } else {
        eprintln!("uni: warning: {}", message);
    }
}

pub fn done(message: &str) {
    if fancy(Stream::Err) {
        let p = Paint::of(Stream::Err);
        eprintln!("{} {}", p.bold_green("✓"), message);
    }
}

/// `✗ message` on standard error, for people only.
pub fn failed(message: &str) {
    if fancy(Stream::Err) {
        let p = Paint::of(Stream::Err);
        eprintln!("{} {}", p.bold_red("✗"), message);
    }
}

/// `! message` on standard error, for people only.
pub fn warned(message: &str) {
    if fancy(Stream::Err) {
        let p = Paint::of(Stream::Err);
        eprintln!("{} {}", p.bold_yellow("!"), message);
    }
}

/// A duration as people read it: `85ms`, `1.24s`, `2m 05s`.
pub fn duration(d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1 {
        format!("{}µs", d.as_micros())
    } else if ms < 1000 {
        format!("{}ms", ms)
    } else if ms < 60_000 {
        format!("{:.2}s", d.as_secs_f64())
    } else {
        format!("{}m {:02}s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

/// A size as people read it: `812 KB`, `1.4 MB`.
pub fn size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {}", one)
    } else {
        format!("{} {}s", n, one)
    }
}

/// A spinner on standard error while something slow runs. It appears only on a terminal, and
/// only if the work takes longer than a moment; stopping it leaves no trace.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Spinner {
    pub fn start(label: &str) -> Spinner {
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let thread = if fancy(Stream::Err) {
            let stop = stop.clone();
            let label = label.to_string();
            let p = Paint::of(Stream::Err);
            Some(std::thread::spawn(move || {
                const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                let mut i = 0;
                let mut drawn = false;
                // Fast work finishes before anything is drawn.
                while !stop.load(Ordering::Relaxed) {
                    if started.elapsed() >= Duration::from_millis(120) {
                        let secs = started.elapsed().as_secs_f64();
                        let time = if secs >= 1.0 { p.dim(&format!(" {:.1}s", secs)) } else { String::new() };
                        eprint!("\r\x1b[2K{} {}{}", p.cyan(FRAMES[i % FRAMES.len()]), label, time);
                        let _ = std::io::stderr().flush();
                        drawn = true;
                        i += 1;
                    }
                    std::thread::sleep(Duration::from_millis(if drawn { 80 } else { 20 }));
                }
                if drawn {
                    eprint!("\r\x1b[2K");
                    let _ = std::io::stderr().flush();
                }
            }))
        } else {
            None
        };
        Spinner { stop, thread }
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The help text. One command per row: its name and arguments, what it does, and its options.
pub fn help(version: &str, s: Stream) -> String {
    let p = Paint::of(s);
    let sections: [(&str, &[(&str, &str, &str)]); 4] = [
        (
            "Run and build",
            &[
                ("run FILE [ARGS...]", "Build and run; a folder means its main.uni", "--release  --checked  --watch  --sanitize=LIST  --profile (before FILE)"),
                ("dev FILE [ARGS...]", "Run, and put changed code into the running program", ""),
                ("run:ios [FILE] [ARGS...]", "Run as an app on an iPhone or simulator, found for you", "--device NAME  --release  (`uni run --ios`; FILE defaults to this project)"),
                ("run:android [FILE]", "Run as an app on an Android phone or emulator, found for you", "--device NAME  --release  (`uni run --android`)"),
                ("dev:ios, dev:android [FILE]", "The same, built and opened again whenever a file changes", "--device NAME  --release"),
                ("devices", "List phones, simulators and emulators", "--ios  --android"),
                ("build FILE", "Build an executable", "--release  --checked  --cpu native  -g  -o PATH  --emit-c  --test\n--profile  --strip  --static  --target TRIPLE  --sanitize=LIST\n--app  --sign ID  --dmg  --notarize"),
                ("test [PATHS...]", "Run the `test` blocks and doc tests of files and folders", "--filter TEXT  --jobs N  --timeout SECS  --format text|json|junit\n--list  --changed  --fail-fast  --coverage  --coverage-out FILE  --std\n--sanitize=LIST"),
                ("bench [PATHS...]", "Time the `@bench` functions in a release build", "--filter TEXT  --format json"),
                ("check [PATHS...]", "Report errors without building (default: this folder)", "--json  --target SYSTEM  --all-targets"),
            ],
        ),
        (
            "Code",
            &[
                ("fmt [PATHS...]", "Rewrite files in the canonical format", "--check"),
                ("fix [PATHS...]", "Apply every safe fix", ""),
                ("doc [PATH]", "Write documentation from `///` comments, as HTML or JSON", "-o DIR  --std  --format html|json"),
                ("explain [CODE]", "Describe an error code, or list them all", ""),
                ("lsp", "The language server, started by editors (`uni lsp --help`)", ""),
                ("debugger", "Set up lldb and gdb to show Uni values; build with `-g`", ""),
            ],
        ),
        (
            "Packages",
            &[
                ("new NAME", "Make a project folder", ""),
                ("add NAME GIT_URL [VERSION]", "Add a dependency", "--rev REV  --path DIR"),
                ("remove NAME", "Remove a dependency", ""),
                ("update [NAMES...]", "Move dependencies to their newest compatible versions", ""),
                ("fetch", "Download every dependency in uni.lock", ""),
                ("deps", "List the packages the project uses", ""),
            ],
        ),
        (
            "Other",
            &[("clean", "Remove the cached builds", ""), ("help", "Show this text", ""), ("--version", "Show the version", "")],
        ),
    ];
    let mut out = format!("{} {}\n\n{} uni <command> [options]\n", p.bold("uni"), version, p.bold("Usage:"));
    for (title, rows) in sections {
        out.push_str(&format!("\n{}\n", p.bold(title)));
        for (cmd, what, opts) in rows {
            let (name, args) = cmd.split_once(' ').unwrap_or((cmd, ""));
            let pad = " ".repeat(28usize.saturating_sub(cmd.len()));
            let shown = if args.is_empty() { p.bold_cyan(name) } else { format!("{} {}", p.bold_cyan(name), p.cyan(args)) };
            out.push_str(&format!("  {}{}{}\n", shown, pad, what));
            // A long list of options goes on over several lines.
            for line in opts.split('\n').filter(|l| !l.is_empty()) {
                out.push_str(&format!("  {}{}\n", " ".repeat(28), p.dim(line)));
            }
        }
    }
    out
}
