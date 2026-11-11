use std::env;

fn fib(n: u64) -> u64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn sieve(n: usize) -> u64 {
    let mut flags = vec![0u8; n + 1];
    let mut i = 2;
    while i * i <= n {
        if flags[i] == 0 {
            for j in (i * i..=n).step_by(i) {
                flags[j] = 1;
            }
        }
        i += 1;
    }
    flags[2..].iter().filter(|&&f| f == 0).count() as u64
}

fn mandel(w: i32, h: i32, maxit: i32) -> u64 {
    let mut total = 0u64;
    for py in 0..h {
        let y0 = py as f64 / h as f64 * 2.0 - 1.0;
        for px in 0..w {
            let x0 = px as f64 / w as f64 * 3.0 - 2.0;
            let (mut x, mut y) = (0.0f64, 0.0f64);
            let mut it = 0;
            while it < maxit {
                let (x2, y2) = (x * x, y * y);
                if x2 + y2 > 4.0 {
                    break;
                }
                y = 2.0 * x * y + y0;
                x = x2 - y2 + x0;
                it += 1;
            }
            total += it as u64;
        }
    }
    total
}

#[inline(never)]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn dot_bench(n: usize, reps: usize) -> f64 {
    let mut a: Vec<f32> = (0..n).map(|i| (i % 1000) as f32 * 0.001).collect();
    let b: Vec<f32> = (0..n).map(|i| ((i * 7) % 1000) as f32 * 0.001).collect();
    let mut total = 0.0f64;
    for r in 0..reps {
        a[r % n] += 1.0;
        total += dot(&a, &b) as f64;
    }
    total
}

struct Node {
    l: Option<Box<Node>>,
    r: Option<Box<Node>>,
}

fn make(d: u32) -> Box<Node> {
    if d == 0 {
        Box::new(Node { l: None, r: None })
    } else {
        Box::new(Node { l: Some(make(d - 1)), r: Some(make(d - 1)) })
    }
}

fn check(n: &Node) -> u64 {
    match (&n.l, &n.r) {
        (Some(l), Some(r)) => 1 + check(l) + check(r),
        _ => 1,
    }
}

fn trees(depth: u32, iters: u32) -> u64 {
    let mut total = 0;
    for _ in 0..iters {
        let t = make(depth);
        total += check(&t);
    }
    total
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let num = |i: usize| -> usize { args[i].parse().unwrap() };
    match args[1].as_str() {
        "fib" => println!("{}", fib(num(2) as u64)),
        "sieve" => println!("{}", sieve(num(2))),
        "mandel" => println!("{}", mandel(num(2) as i32, num(3) as i32, num(4) as i32)),
        "dot" => println!("{:.3}", dot_bench(num(2), num(3))),
        "trees" => println!("{}", trees(num(2) as u32, num(3) as u32)),
        _ => std::process::exit(2),
    }
}
