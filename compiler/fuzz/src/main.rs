//! `uni-fuzz`: random programs for the Uni compiler, a differential harness that builds and
//! runs each one several ways, front-end fuzzing with broken source, and a reducer.
//! See "Fuzzing" in CONTRIBUTING.md.

mod gen;
mod harness;
mod parsers;
mod reduce;
mod rng;

use std::path::PathBuf;
use std::time::{Duration, Instant};

fn usage() -> ! {
    eprintln!(
        "usage:
  uni-fuzz gen SEED [--with F] [--without F]     print the program for SEED
  uni-fuzz run [--seeds A..B] [--time SECS] [--jobs N] [--quick] [--front] [--out DIR]
                                                 generate, check, build and run; report failures
  uni-fuzz run --check-only [--seeds A..B]       only generate and check, hundreds a second
  uni-fuzz one SEED [--quick]                    run the harness on one seed and show each step
  uni-fuzz front [--seeds A..B] [--time SECS]    only the front-end fuzzing (broken source)
  uni-fuzz reduce FILE [--kind KIND] [-o OUT]    shrink a failing program, keeping its failure
  uni-fuzz features                              list the feature names
  uni-fuzz parsers [TARGET,...] [--time SECS] [--jobs N] [--replay] [--modes debug,release]
                                                 fuzz the standard library's parsers (fuzz/targets)
  uni-fuzz parser-one TARGET FILE                run one input through a parser target

options:
  --uni PATH     the compiler (default: compiler/target/release/uni, or $UNI)
  --with F, --without F
                 turn a feature on or off in every program (repeatable)
  --quick        only debug and --release builds with the default C compiler
  --no-sanitize  skip the gcc ASan/UBSan build"
    );
    std::process::exit(2)
}

pub struct Args {
    pub rest: Vec<String>,
    pub seeds: Option<(u64, u64)>,
    pub time: Option<Duration>,
    pub jobs: usize,
    pub quick: bool,
    pub check_only: bool,
    pub front: bool,
    pub sanitize: bool,
    pub out: PathBuf,
    pub uni: PathBuf,
    pub opts: gen::Options,
    pub kind: Option<String>,
    pub output: Option<PathBuf>,
    pub replay: bool,
    pub parser_modes: Vec<String>,
}

impl Args {
    /// Arguments with nothing set but the compiler, for helper threads.
    pub fn with_uni(uni: PathBuf) -> Args {
        Args {
            rest: vec![],
            seeds: None,
            time: None,
            jobs: 1,
            quick: false,
            check_only: false,
            front: false,
            sanitize: true,
            out: PathBuf::new(),
            uni,
            opts: gen::Options { without: vec![], with: vec![] },
            kind: None,
            output: None,
            replay: false,
            parser_modes: vec![],
        }
    }
}

fn default_uni() -> PathBuf {
    if let Ok(u) = std::env::var("UNI") {
        return PathBuf::from(u);
    }
    // compiler/fuzz -> compiler/target/release/uni
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.parent().unwrap().join("target/release/uni")
}

fn parse_args() -> (String, Args) {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_else(|| usage());
    let mut a = Args {
        rest: vec![],
        seeds: None,
        time: None,
        jobs: 2,
        quick: false,
        check_only: false,
        front: false,
        sanitize: true,
        out: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("work"),
        uni: default_uni(),
        opts: gen::Options { without: vec![], with: vec![] },
        kind: None,
        output: None,
        replay: false,
        parser_modes: vec![],
    };
    while let Some(x) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match x.as_str() {
            "--seeds" => {
                let v = val();
                let (lo, hi) = v.split_once("..").unwrap_or_else(|| usage());
                a.seeds = Some((lo.parse().unwrap_or_else(|_| usage()), hi.parse().unwrap_or_else(|_| usage())));
            }
            "--time" => a.time = Some(Duration::from_secs(val().parse().unwrap_or_else(|_| usage()))),
            "--jobs" | "-j" => a.jobs = val().parse().unwrap_or_else(|_| usage()),
            "--quick" => a.quick = true,
            "--check-only" => a.check_only = true,
            "--front" => a.front = true,
            "--no-sanitize" => a.sanitize = false,
            "--out" => a.out = PathBuf::from(val()),
            "--uni" => a.uni = PathBuf::from(val()),
            "--with" => a.opts.with.push(val()),
            "--without" => a.opts.without.push(val()),
            "--kind" => a.kind = Some(val()),
            "--replay" => a.replay = true,
            "--modes" => a.parser_modes = val().split(',').map(|x| x.to_string()).collect(),
            "-o" => a.output = Some(PathBuf::from(val())),
            "-h" | "--help" => usage(),
            _ if x.starts_with('-') => usage(),
            _ => a.rest.push(x),
        }
    }
    for f in a.opts.with.iter().chain(a.opts.without.iter()) {
        if !gen::FEATURE_NAMES.contains(&f.as_str()) {
            eprintln!("unknown feature `{}`; `uni-fuzz features` lists them", f);
            std::process::exit(2);
        }
    }
    (cmd, a)
}

fn main() {
    let (cmd, args) = parse_args();
    match cmd.as_str() {
        "gen" => {
            let seed: u64 = args.rest.first().and_then(|s| s.parse().ok()).unwrap_or_else(|| usage());
            print!("{}", gen::generate(seed, &args.opts));
        }
        "features" => {
            for f in gen::FEATURE_NAMES {
                println!("{}", f);
            }
        }
        "run" => {
            let start = Instant::now();
            let code = harness::run(&args, start);
            std::process::exit(code);
        }
        "one" => {
            let seed: u64 = args.rest.first().and_then(|s| s.parse().ok()).unwrap_or_else(|| usage());
            std::process::exit(harness::one(&args, seed));
        }
        "front" => {
            let start = Instant::now();
            std::process::exit(harness::front_only(&args, start));
        }
        "reduce" => {
            let file = args.rest.first().cloned().unwrap_or_else(|| usage());
            std::process::exit(reduce::run(&args, &PathBuf::from(file)));
        }
        "parsers" => std::process::exit(parsers::run(&args, args.replay)),
        "parser-one" => std::process::exit(parsers::one(&args)),
        _ => usage(),
    }
}
