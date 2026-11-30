#!/usr/bin/env python3
"""Writes large Uni projects for measuring the compiler (docs/compile-performance.md).

    python3 bench/compile/gen.py OUT_DIR --lines 50000 --files 200
    python3 bench/compile/gen.py OUT_DIR --shape enum2000
    python3 bench/compile/gen.py --all bench/compile/out

A project is a folder with `uni.toml` and `main.uni`, and its other files in folders of up
to 20 (`pkg/g00/f000.uni`), so imports go through modules of several levels. Each file is a
run of blocks chosen in turn from a mix: structs with methods and string interpolation,
enums with payloads and `match`, generic code used with several types, interfaces with
`any`, closures and iterator chains, async functions, and `json`, `http` and `sql` from the
standard library. Each file imports two earlier ones and calls into them, and `main` calls
every file, so every function is reachable. The output is the same for the same arguments.

The shapes are the pathological ones: one function of 5,000 lines (`bigfn`), deeply nested
expressions and blocks (`deep`), an enum of 2,000 variants matched exhaustively
(`enum2000`), long method chains (`chains`), a generic function and struct used with 300
types (`generic300`) and a constant table of 5,000 rows (`consts`).
"""

import argparse
import os
import sys

# The projects `--all` writes: name, lines, files, or a shape.
SIZES = [
    ("lines1k", 1_000, 4),
    ("lines10k", 10_000, 40),
    ("lines50k", 50_000, 200),
    ("lines200k", 200_000, 500),
]
SHAPES = ["bigfn", "deep", "enum2000", "chains", "generic300", "consts"]


def block_struct(f, k):
    n = f"S{f}x{k}"
    return f"""pub struct {n} {{
    pub id: i64
    pub name: String
    pub score: f64 = 0.0
    pub tags: List<String> = List<String>.new()

    pub fn new(id: i64, name: str): {n} {{
        return {n} {{ id: id, name: name.copy() }}
    }}

    pub fn label(self): String {{
        return "{n}#{{self.id}} {{self.name}} ({{self.score:.2}}, {{self.tags.len}} tags)"
    }}

    pub fn bump(mut self, by: f64) {{
        self.score += by
        if self.score > 100.0 {{
            self.score = 100.0
        }}
        self.tags.push("bumped {{by}}")
    }}

    pub fn weight(self): i64 {{
        var total = self.id * 3
        for t in self.tags {{
            total += t.len
        }}
        return total + self.name.len
    }}
}}

pub fn use_{n.lower()}(seed: i64): i64 {{
    var s = {n}.new(seed, "item{{seed}}")
    s.bump(1.5)
    s.bump(2.5)
    const text = s.label()
    return s.weight() + text.len
}}
"""


def block_enum(f, k):
    n = f"E{f}x{k}"
    return f"""pub enum {n} {{
    Empty
    One(value: i64)
    Pair(left: i64, right: i64)
    Named(name: String, size: i64)
    Ratio(top: f64, bottom: f64)
}}

pub fn make_{n.lower()}(i: i64): {n} {{
    return match i % 5 {{
        0 => {n}.Empty
        1 => {n}.One(i)
        2 => {n}.Pair(i, i * 2)
        3 => {n}.Named("n{{i}}", i)
        _ => {n}.Ratio(i as f64, 2.0)
    }}
}}

pub fn score_{n.lower()}(e: {n}): i64 {{
    return match e {{
        Empty => 0
        One(v) if v > 10 => v * 2
        One(v) => v
        Pair(a, b) => a + b
        Named(name, size) => name.len + size
        Ratio(t, b) => (t / b) as i64
    }}
}}

pub fn describe_{n.lower()}(e: {n}): String {{
    match e {{
        Empty => {{
            return "empty"
        }}
        One(v) => {{
            return "one {{v}}"
        }}
        Pair(a, b) => {{
            return "pair {{a}} {{b}}"
        }}
        Named(name, size) => {{
            return "named {{name}} of {{size}}"
        }}
        Ratio(t, b) => {{
            return "ratio {{t:.1}}/{{b:.1}}"
        }}
    }}
}}

pub fn use_{n.lower()}(seed: i64): i64 {{
    var total = 0
    for i in seed..seed + 10 {{
        const e = make_{n.lower()}(i)
        total += score_{n.lower()}(e) + describe_{n.lower()}(e).len
    }}
    return total
}}
"""


def block_generic(f, k):
    n = f"G{f}x{k}"
    return f"""pub struct {n}<T> {{
    items: List<T>
    limit: i64

    pub fn new(limit: i64): {n}<T> {{
        return {n}<T> {{ items: [], limit: limit }}
    }}

    pub fn add(mut self, own item: T) {{
        if self.items.len < self.limit {{
            self.items.push(item)
        }}
    }}

    pub fn size(self): i64 {{
        return self.items.len
    }}
}}

pub fn largest_{n.lower()}<T: Ord>(items: [T]): i64 {{
    var best = 0
    for i in 1..items.len {{
        if items[i] > items[best] {{
            best = i
        }}
    }}
    return best
}}

struct P{f}x{k} {{
    a: i64
    b: i64
}}

pub fn use_{n.lower()}(seed: i64): i64 {{
    var ints = {n}<i64>.new(8)
    var texts = {n}<String>.new(8)
    var floats = {n}<f64>.new(8)
    var pairs = {n}<P{f}x{k}>.new(8)
    for i in 0..10 {{
        ints.add(seed + i)
        texts.add("t{{i}}")
        floats.add(i as f64 * 0.5)
        pairs.add(P{f}x{k} {{ a: i, b: seed }})
    }}
    const xs = [seed, 3, 9, 1]
    const ws = ["b", "a", "c"]
    const ps = [P{f}x{k} {{ a: 1, b: 2 }}, P{f}x{k} {{ a: 2, b: 1 }}]
    return ints.size() + texts.size() + floats.size() + pairs.size() + largest_{n.lower()}(xs) + largest_{n.lower()}(ws) + largest_{n.lower()}(ps)
}}
"""


def block_iface(f, k):
    n = f"I{f}x{k}"
    return f"""pub interface {n} {{
    fn area(self): f64
    fn name(self): String
}}

pub struct Circle{f}x{k} implements {n} {{
    radius: f64

    fn area(self): f64 {{
        return 3.14159 * self.radius * self.radius
    }}

    fn name(self): String {{
        return "circle {{self.radius}}"
    }}
}}

pub struct Square{f}x{k} implements {n} {{
    side: f64

    fn area(self): f64 {{
        return self.side * self.side
    }}

    fn name(self): String {{
        return "square {{self.side}}"
    }}
}}

fn describe_{n.lower()}<T: {n}>(shape: T): String {{
    return "{{shape.name()}} with area {{shape.area():.2}}"
}}

fn total_{n.lower()}(shapes: [Box<any {n}>]): f64 {{
    var total = 0.0
    for s in shapes {{
        total += s.area()
    }}
    return total
}}

pub fn use_{n.lower()}(seed: i64): i64 {{
    const c = Circle{f}x{k} {{ radius: seed as f64 }}
    const s = Square{f}x{k} {{ side: 2.0 }}
    const shapes: List<Box<any {n}>> = [Box.new(c), Box.new(s), Box.new(Square{f}x{k} {{ side: 3.0 }})]
    return describe_{n.lower()}(c).len + describe_{n.lower()}(s).len + total_{n.lower()}(shapes) as i64
}}
"""


def block_closures(f, k):
    n = f"c{f}x{k}"
    return f"""fn apply_{n}(value: i64, g: fn(i64): i64): i64 {{
    return g(g(value))
}}

fn adder_{n}(amount: i64): fn(i64): i64 {{
    return (x) => x + amount
}}

pub fn use_{n}(seed: i64): i64 {{
    const numbers = [seed, 2, 3, 4, 5, 6, 7, 8]
    const evens = numbers.iter().filter((x) => x % 2 == 0).map((x) => x * x).to_list()
    var total = numbers.iter().map((x) => x + 1).sum()
    total += apply_{n}(seed, (x) => x * 2)
    const add = adder_{n}(seed)
    total += add(10)
    var words: List<String> = ["pear", "fig", "banana", "kiwi{{seed}}"]
    words.sort_by((a, b) => a.len < b.len)
    var count = 0
    for w in words {{
        if w.len > 3 {{
            count += 1
        }}
    }}
    const steps: List<fn(i64): i64> = [adder_{n}(1), (x) => x * 3, adder_{n}(-2)]
    var v = seed
    for s in steps {{
        v = s(v)
    }}
    return total + evens.len + count + v
}}
"""


def block_async(f, k):
    n = f"a{f}x{k}"
    return f"""async fn step_{n}(x: i64): Result<i64> {{
    if x < 0 {{
        return error("negative {{x}}")
    }}
    return x * 2
}}

async fn chain_{n}(own items: List<i64>): Result<i64> {{
    var total = 0
    for x in items {{
        total += await step_{n}(x)?
    }}
    return total
}}

pub async fn use_{n}(seed: i64): i64 {{
    const t = chain_{n}([seed, 1, 2, 3])
    const got = match await t {{
        Ok(v) => v
        Err(e) => e.message.len
    }}
    const bad = match await chain_{n}([1, -1]) {{
        Ok(v) => v
        Err(e) => e.message.len
    }}
    return got + bad
}}
"""


def block_json(f, k):
    n = f"j{f}x{k}"
    return f"""pub fn build_{n}(seed: i64): json.Value {{
    var out = json.object()
    out.set("id", json.int(seed))
    out.set("name", json.text("user{{seed}}"))
    out.set("ok", json.boolean(seed % 2 == 0))
    var tags = json.array()
    for i in 0..3 {{
        tags.push(json.text("tag{{i}}"))
    }}
    out.set("tags", tags)
    return out
}}

pub fn use_{n}(seed: i64): i64 {{
    const v = build_{n}(seed)
    const text = v.to_json()
    return match json.parse(text) {{
        Ok(back) => (back.get("id").as_int() ?? 0) + back.get("tags").len() + (back.get("name").as_text() ?? "").len
        Err(e) => e.message.len
    }}
}}
"""


def block_http(f, k):
    n = f"h{f}x{k}"
    return f"""async fn hello_{n}(req: http.Request): http.Response {{
    const name = req.query("name") ?? "world"
    return http.text(200, "hello, {{name}} from {n}")
}}

async fn user_{n}(req: http.Request): http.Response {{
    var v = json.object()
    v.set("id", json.text(req.param("id") ?? "?"))
    v.set("path", json.text(req.path()))
    return http.json(200, v)
}}

pub fn routes_{n}(mut r: http.Router) {{
    r.get("/{n}/hello", hello_{n})
    r.get("/{n}/users/:id", user_{n})
}}

pub fn use_{n}(seed: i64): i64 {{
    var r = http.Router {{}}
    routes_{n}(mut r)
    return seed + 1
}}
"""


def block_sql(f, k):
    n = f"q{f}x{k}"
    return f"""pub fn params_{n}(id: i64, title: str): List<sql.Value> {{
    return [sql.int(id), sql.text(title), sql.real(id as f64 / 3.0), sql.boolean(id % 2 == 0)]
}}

pub async fn add_{n}(db: Box<any sql.Database>, title: str): Result<i64> {{
    await db.exec("insert into notes (title) values (?)", params_{n}(1, title))?
    const rows = await db.query("select count(*) as n from notes")?
    return rows[0].int("n")
}}

pub fn use_{n}(seed: i64): i64 {{
    const ps = params_{n}(seed, "title {{seed}}")
    var total = 0
    for p in ps {{
        total += match p.as_int() {{
            Some(v) => v
            None => p.display().len
        }}
    }}
    return total
}}
"""


BLOCKS = [block_struct, block_enum, block_generic, block_iface, block_closures, block_async, block_json, block_http, block_sql]
# What each block defines that a caller runs: its `use_` function, and whether it is async.
USE = {
    block_struct: lambda f, k: (f"use_s{f}x{k}", False),
    block_enum: lambda f, k: (f"use_e{f}x{k}", False),
    block_generic: lambda f, k: (f"use_g{f}x{k}", False),
    block_iface: lambda f, k: (f"use_i{f}x{k}", False),
    block_closures: lambda f, k: (f"use_c{f}x{k}", False),
    block_async: lambda f, k: (f"use_a{f}x{k}", True),
    block_json: lambda f, k: (f"use_j{f}x{k}", False),
    block_http: lambda f, k: (f"use_h{f}x{k}", False),
    block_sql: lambda f, k: (f"use_q{f}x{k}", False),
}


def module_path(f):
    """The import path and file path of file `f`: `pkg.g03.f061`, `pkg/g03/f061.uni`."""
    g = f // 20
    return f"pkg.g{g:02}.f{f:03}", os.path.join("pkg", f"g{g:02}", f"f{f:03}.uni")


def write(path, text):
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    with open(path, "w") as fh:
        fh.write(text)


def gen_file(f, lines):
    """File `f`, about `lines` long: blocks in turn, then `run_f` calling each of them and
    `entry_f` from two earlier files."""
    imports = ["import json", "import http", "import sql"]
    deps = sorted({(f * 7 + 3) % f, (f * 13 + 5) % f}) if f > 1 else ([0] if f == 1 else [])
    for d in deps:
        imports.append(f"import {module_path(d)[0]} as dep{d}")
    body, calls, n, k = [], [], 0, 0
    while n < lines - 30 or k == 0:
        b = BLOCKS[(f + k) % len(BLOCKS)]
        text = b(f, k)
        body.append(text)
        n += text.count("\n") + 1
        name, is_async = USE[b](f, k)
        calls.append((name, is_async))
        k += 1
    run = [f"pub async fn run_f{f}(seed: i64): i64 {{", "    var total = 0"]
    for name, is_async in calls:
        run.append(f"    total += {'await ' if is_async else ''}{name}(seed)")
    for d in deps:
        run.append(f"    total += dep{d}.entry_f{d}(seed + {f})")
    run += ["    return total", "}", ""]
    entry = [f"pub fn entry_f{f}(seed: i64): i64 {{", f"    return seed * {f + 1} + {len(calls)}", "}", ""]
    return "\n".join(imports) + "\n\n" + "\n".join(body) + "\n" + "\n".join(run) + "\n" + "\n".join(entry)


def gen_project(out, lines, files):
    write(os.path.join(out, "uni.toml"), '[package]\nname = "generated"\nversion = "0.1.0"\n')
    per = max(40, lines // files)
    main = []
    for f in range(files):
        write(os.path.join(out, module_path(f)[1]), gen_file(f, per))
        main.append(f"import {module_path(f)[0]} as f{f}")
    main += ["", "async fn main() {", "    var total = 0"]
    for f in range(files):
        main.append(f"    total += await f{f}.run_f{f}({f})")
    main += ['    print("total {total}")', "}", ""]
    write(os.path.join(out, "main.uni"), "\n".join(main))


# The pathological shapes. Each is a project whose `main.uni` uses what the other file holds.


def shape_bigfn(out):
    """One function of about 5,000 lines: straight-line code, branches and loops over
    variables declared all through it."""
    lines = ["pub fn big(seed: i64): i64 {", "    var total = seed"]
    i = 0
    while len(lines) < 5000:
        lines += [
            f"    const v{i} = total * {i % 7 + 1} + {i}",
            f"    var w{i} = v{i} % 1000",
            f"    if w{i} > {i % 500} {{",
            f"        w{i} -= {i % 13}",
            "    } else {",
            f"        w{i} += {i % 11}",
            "    }",
            f"    for j in 0..{i % 3 + 1} {{",
            f"        w{i} += j",
            "    }",
            f'    const s{i} = "step {i}: {{w{i}}}"',
            f"    total = (total + w{i} + s{i}.len) % 1000003",
        ]
        i += 1
    lines += ["    return total", "}", ""]
    write(os.path.join(out, "big.uni"), "\n".join(lines))
    write(os.path.join(out, "main.uni"), 'import big\n\nfn main() {\n    print(big.big(3))\n}\n')


def shape_deep(out):
    """Expressions nested 200 deep, blocks nested 100 deep, and many of each."""
    lines = []
    for k in range(20):
        expr = "x"
        for d in range(200):
            expr = f"({expr} + {d % 9}) * 1" if d % 2 else f"({expr} - {d % 7})"
        lines += [f"pub fn expr{k}(x: i64): i64 {{", f"    return {expr}", "}", ""]
        body = [f"pub fn blocks{k}(x: i64): i64 {{", "    var t = x"]
        depth = 100
        for d in range(depth):
            ind = "    " * (d + 1)
            body.append(f"{ind}if t > {d - 1000} {{")
            body.append(f"{ind}    t += {d % 5}")
        for d in reversed(range(depth)):
            body.append("    " * (d + 1) + "}")
        body += ["    return t", "}", ""]
        lines += body
    write(os.path.join(out, "deep.uni"), "\n".join(lines))
    calls = " + ".join(f"deep.expr{k}(1) + deep.blocks{k}(1)" for k in range(20))
    write(os.path.join(out, "main.uni"), f"import deep\n\nfn main() {{\n    print({calls})\n}}\n")


def shape_enum2000(out):
    """An enum of 2,000 variants, a third with payloads, and five functions that match it
    exhaustively, one with a guard on each payload."""
    n = 2000
    lines = ["pub enum Big {"]
    for i in range(n):
        lines.append(f"    V{i}(x: i64)" if i % 3 == 0 else f"    V{i}")
    lines += ["}", ""]
    for m in range(5):
        lines += [f"pub fn code{m}(b: Big): i64 {{", "    return match b {"]
        for i in range(n):
            if i % 3 == 0:
                if m == 0:
                    lines.append(f"        V{i}(x) if x > {i} => x + {i}")
                lines.append(f"        V{i}(x) => x * {m + 1}")
            else:
                lines.append(f"        V{i} => {i * (m + 1)}")
        lines += ["    }", "}", ""]
    lines += ["pub fn make(i: i64): Big {", "    return match i % 4 {"]
    for i in range(3):
        lines.append(f"        {i} => Big.V{i * 3}(i)" if i % 3 == 0 else f"        {i} => Big.V{i}")
    lines += ["        _ => Big.V1999", "    }", "}", ""]
    write(os.path.join(out, "big_enum.uni"), "\n".join(lines))
    write(os.path.join(out, "main.uni"), "import big_enum\n\nfn main() {\n    var t = 0\n    for i in 0..8 {\n" + "".join(f"        t += big_enum.code{m}(big_enum.make(i))\n" for m in range(5)) + "    }\n    print(t)\n}\n")


def shape_chains(out):
    """Method chains of 60 calls, on a builder struct and on iterators."""
    lines = [
        "pub struct Builder {",
        "    parts: List<String>",
        "    n: i64",
        "",
        "    pub fn new(): Builder {",
        "        return Builder { parts: [], n: 0 }",
        "    }",
        "",
        "    pub fn add(own self, s: str): Builder {",
        "        var b = self",
        "        b.parts.push(s.copy())",
        "        b.n += 1",
        "        return b",
        "    }",
        "",
        "    pub fn count(self): i64 {",
        "        return self.n",
        "    }",
        "}",
        "",
    ]
    for k in range(100):
        chain = "Builder.new()" + "".join(f'.add("p{j}")' for j in range(60)) + ".count()"
        it = "xs.iter()" + "".join(f".map((x) => x + {j})" if j % 2 else f".filter((x) => x > {j - 100})" for j in range(40)) + ".sum()"
        lines += [f"pub fn chain{k}(seed: i64): i64 {{", f"    const xs = [seed, 1, 2, 3]", f"    return {chain} + {it}", "}", ""]
    write(os.path.join(out, "chains.uni"), "\n".join(lines))
    calls = " + ".join(f"chains.chain{k}(1)" for k in range(100))
    write(os.path.join(out, "main.uni"), f"import chains\n\nfn main() {{\n    print({calls})\n}}\n")


def shape_generic300(out):
    """A generic function and a generic struct with methods, each used with 300 types."""
    n = 300
    lines = [
        "pub struct Holder<T> {",
        "    items: List<T>",
        "",
        "    pub fn new(): Holder<T> {",
        "        return Holder<T> { items: [] }",
        "    }",
        "",
        "    pub fn put(mut self, own x: T) {",
        "        self.items.push(x)",
        "    }",
        "",
        "    pub fn size(self): i64 {",
        "        return self.items.len",
        "    }",
        "}",
        "",
        "pub fn biggest<T: Ord>(items: [T]): i64 {",
        "    var best = 0",
        "    for i in 1..items.len {",
        "        if items[i] > items[best] {",
        "            best = i",
        "        }",
        "    }",
        "    return best",
        "}",
        "",
    ]
    for i in range(n):
        lines += [f"pub struct T{i} {{", "    a: i64", f"    s: String", "}", ""]
    lines += ["pub fn all(seed: i64): i64 {", "    var total = 0"]
    for i in range(n):
        lines += [
            f"    var h{i} = Holder<T{i}>.new()",
            f'    h{i}.put(T{i} {{ a: seed + {i}, s: "x" }})',
            f'    total += h{i}.size() + biggest([T{i} {{ a: 1, s: "a" }}, T{i} {{ a: {i}, s: "b" }}])',
        ]
    lines += ["    return total", "}", ""]
    write(os.path.join(out, "gen300.uni"), "\n".join(lines))
    write(os.path.join(out, "main.uni"), "import gen300\n\nfn main() {\n    print(gen300.all(1))\n}\n")


def shape_consts(out):
    """A constant table of 5,000 rows, and a function that reads it."""
    n = 5000
    lines = [f"pub const TABLE: [(str, i64, f64); {n}] = ["]
    for i in range(n):
        lines.append(f'    ("name{i}", {i * 7919 % 100003}, {i}.5),')
    lines += ["]", "", f"pub const SQUARES: [i64; {n}] = ["]
    for i in range(0, n, 10):
        lines.append("    " + ", ".join(str(j * j) for j in range(i, i + 10)) + ",")
    lines += ["]", "", "pub fn total(): i64 {", "    var t = 0", "    for row in TABLE {", "        t += row.1 + row.0.len", "    }", "    for s in SQUARES {", "        t += s % 7", "    }", "    return t", "}", ""]
    write(os.path.join(out, "table.uni"), "\n".join(lines))
    write(os.path.join(out, "main.uni"), "import table\n\nfn main() {\n    print(table.total())\n}\n")


def gen_shape(out, shape):
    write(os.path.join(out, "uni.toml"), f'[package]\nname = "{shape}"\nversion = "0.1.0"\n')
    globals()[f"shape_{shape}"](out)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out", help="the folder to write (with --all, the folder to write every project in)")
    ap.add_argument("--lines", type=int, default=10_000)
    ap.add_argument("--files", type=int, default=40)
    ap.add_argument("--shape", choices=SHAPES)
    ap.add_argument("--all", action="store_true", help="every size of SIZES and every shape, each in a folder of its own")
    a = ap.parse_args()
    if a.all:
        for name, lines, files in SIZES:
            gen_project(os.path.join(a.out, name), lines, files)
        for s in SHAPES:
            gen_shape(os.path.join(a.out, s), s)
    elif a.shape:
        gen_shape(a.out, a.shape)
    else:
        gen_project(a.out, a.lines, a.files)


if __name__ == "__main__":
    sys.exit(main())
