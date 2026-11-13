// The CSV benchmark in Rust: the same work as examples/25_csv_benchmark.uni, with the
// standard library only.
use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Instant;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(2685821657736338717)
    }
    fn below(&mut self, n: u64) -> i64 {
        (self.next() % n) as i64
    }
}

fn generate(target: usize) -> String {
    const CATEGORIES: [&str; 16] =
        ["tools", "garden", "kitchen", "books", "games", "music", "sports", "travel", "office", "health", "beauty", "pets", "toys", "auto", "home", "food"];
    let mut rng = Rng(88172645463325252);
    let mut out = String::with_capacity(target + 256);
    let mut name = String::new();
    let mut id = 0i64;
    out.push_str("id,name,category,quantity,price,n\n");
    while out.len() < target {
        id += 1;
        name.clear();
        for _ in 0..5 + rng.below(8) {
            name.push((97 + rng.below(26)) as u8 as char);
        }
        let category = CATEGORIES[rng.below(16) as usize];
        let quantity = 1 + rng.below(1000);
        let price = rng.below(1000000) as f64 / 100.0;
        let n = rng.below(91);
        writeln!(out, "{},{},{},{},{:.2},{}", id, name, category, quantity, price, n).unwrap();
    }
    out
}

#[derive(Default)]
struct Group {
    count: i64,
    revenue: f64,
}

#[derive(Default)]
struct Table {
    quantity: Vec<i64>,
    price: Vec<f64>,
    n: Vec<i64>,
    name_hash: u64,
    by_category: HashMap<String, Group>,
}

fn parse(text: &str) -> Result<Table, String> {
    let mut t = Table { name_hash: 14695981039346656037, ..Default::default() };
    for line in text.lines().skip(1) {
        let mut fields = line.split(',');
        let mut field = || fields.next().ok_or_else(|| format!("a row is too short: {}", line));
        field()?;
        for b in field()?.bytes() {
            t.name_hash = (t.name_hash ^ b as u64).wrapping_mul(1099511628211);
        }
        let category = field()?;
        let quantity: i64 = field()?.parse().map_err(|_| format!("invalid integer in: {}", line))?;
        let price: f64 = field()?.parse().map_err(|_| format!("invalid number in: {}", line))?;
        let n: i64 = field()?.parse().map_err(|_| format!("invalid integer in: {}", line))?;
        t.quantity.push(quantity);
        t.price.push(price);
        t.n.push(n);
        // The key is copied only when the category is new.
        let group = match t.by_category.get_mut(category) {
            Some(g) => g,
            None => t.by_category.entry(category.to_string()).or_default(),
        };
        group.count += 1;
        group.revenue += quantity as f64 * price;
    }
    Ok(t)
}

fn fib(n: i64) -> i64 {
    let (mut a, mut b) = (0i64, 1i64);
    for _ in 0..n {
        let next = a + b;
        a = b;
        b = next;
    }
    a
}

fn fib_recursive(n: i64) -> i64 {
    if n < 2 {
        n
    } else {
        fib_recursive(n - 1) + fib_recursive(n - 2)
    }
}

fn dot(quantity: &[i64], n: &[i64]) -> i64 {
    quantity.iter().zip(n).map(|(q, n)| q * n).sum()
}

fn peak_memory() -> u64 {
    // Linux: the high-water mark of resident memory, in kB.
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
        .map(|kb| kb * 1024)
        .unwrap_or(0)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let megabytes: usize = if args.len() > 1 { args[1].parse().map_err(|_| "invalid size".to_string())? } else { 50 };
    let quiet = args.len() > 2 && args[2] == "quiet";
    let dir = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let path = format!("{}/rust-csv-benchmark-{}.csv", dir, megabytes);
    let started = Instant::now();
    let mut last = 0u128;
    let mut laps: Vec<(&str, u128)> = vec![];
    let mut lap = |name: &'static str, laps: &mut Vec<(&str, u128)>| {
        let now = started.elapsed().as_millis();
        laps.push((name, now - last));
        last = now;
    };
    println!("csv benchmark: {} MB", megabytes);

    let bytes;
    {
        let text = generate(megabytes * 1048576);
        lap("generate", &mut laps);
        bytes = text.len();
        std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {}", path, e))?;
        lap("write", &mut laps);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path, e))?;
    lap("read", &mut laps);
    let table = parse(&text)?;
    lap("parse", &mut laps);
    let rows = table.price.len();
    println!("rows                {}", rows);
    println!("bytes               {}", bytes);

    let total_quantity: i64 = table.quantity.iter().sum();
    let (mut low, mut high, mut sum, mut revenue) = (table.price[0], table.price[0], 0.0, 0.0);
    for (i, &p) in table.price.iter().enumerate() {
        if p < low {
            low = p;
        }
        if p > high {
            high = p;
        }
        sum += p;
        revenue += table.quantity[i] as f64 * p;
    }
    lap("sums", &mut laps);
    println!("total quantity      {}", total_quantity);
    println!("price min max mean  {:.2} {:.2} {:.4}", low, high, sum / rows as f64);
    println!("revenue             {:.2}", revenue);

    let mut names: Vec<&String> = table.by_category.keys().collect();
    names.sort_by(|a, b| table.by_category[*b].revenue.total_cmp(&table.by_category[*a].revenue));
    for name in &names[0..3] {
        let g = &table.by_category[*name];
        println!("category            {} {} {:.2}", name, g.count, g.revenue);
    }
    lap("groups", &mut laps);

    let mut sorted = table.price.clone();
    sorted.sort_by(f64::total_cmp);
    lap("sort", &mut laps);
    println!("median p99 price    {:.2} {:.2}", sorted[rows / 2], sorted[rows * 99 / 100]);

    let mut fib_sum = 0i64;
    for &n in &table.n {
        fib_sum = fib_sum.wrapping_add(fib(n));
    }
    lap("fibonacci", &mut laps);
    println!("fibonacci sum       {}", fib_sum);
    println!("fib_recursive(35)   {}", fib_recursive(std::hint::black_box(35)));
    lap("recursion", &mut laps);
    println!("name hash           {}", table.name_hash);

    let serial = dot(&table.quantity, &table.n);
    let parallel: i64 = std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|part| {
                let (lo, hi) = (rows * part / 4, rows * (part + 1) / 4);
                let (q, n) = (&table.quantity[lo..hi], &table.n[lo..hi]);
                s.spawn(move || dot(q, n))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });
    lap("threads", &mut laps);
    println!("products            {} {}", serial, if parallel == serial { "threads agree" } else { "THREADS DISAGREE" });

    let _ = std::fs::remove_file(&path);
    if !quiet {
        println!("\nphase          ms");
        for (name, ms) in &laps {
            println!("{:<12}{:>5}", name, ms);
        }
        println!("total       {:>5}", started.elapsed().as_millis());
        println!("peak memory {:>5} MB", peak_memory() / 1048576);
    }
    Ok(())
}
