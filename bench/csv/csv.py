# The CSV benchmark in Python: the same work as examples/25_csv_benchmark.uni, with the
# standard library only.
import os
import resource
import sys
import time
from concurrent.futures import ThreadPoolExecutor

MASK = (1 << 64) - 1


def generate(target):
    categories = ["tools", "garden", "kitchen", "books", "games", "music", "sports", "travel",
                  "office", "health", "beauty", "pets", "toys", "auto", "home", "food"]
    state = 88172645463325252

    def below(n):
        nonlocal state
        state ^= state >> 12
        state ^= (state << 25) & MASK
        state ^= state >> 27
        return ((state * 2685821657736338717) & MASK) % n

    parts = ["id,name,category,quantity,price,n\n"]
    size = len(parts[0])
    ident = 0
    while size < target:
        ident += 1
        name = "".join(chr(97 + below(26)) for _ in range(5 + below(8)))
        category = categories[below(16)]
        quantity = 1 + below(1000)
        price = below(1000000) / 100.0
        n = below(91)
        row = f"{ident},{name},{category},{quantity},{price:.2f},{n}\n"
        parts.append(row)
        size += len(row)
    return "".join(parts)


def fib(n):
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a


def fib_recursive(n):
    return n if n < 2 else fib_recursive(n - 1) + fib_recursive(n - 2)


def dot(quantity, n, lo, hi):
    total = 0
    for i in range(lo, hi):
        total += quantity[i] * n[i]
    return total


def signed(x):
    x &= MASK
    return x - (1 << 64) if x >= 1 << 63 else x


def main():
    megabytes = int(sys.argv[1]) if len(sys.argv) > 1 else 50
    quiet = len(sys.argv) > 2 and sys.argv[2] == "quiet"
    path = f"{os.environ.get('TMPDIR', '/tmp')}/python-csv-benchmark-{megabytes}.csv"
    started = time.monotonic()
    last = started
    laps = []

    def lap(name):
        nonlocal last
        now = time.monotonic()
        laps.append((name, int((now - last) * 1000)))
        last = now

    print(f"csv benchmark: {megabytes} MB")
    text = generate(megabytes * 1048576)
    lap("generate")
    size = len(text)
    with open(path, "w") as f:
        f.write(text)
    del text
    lap("write")
    with open(path) as f:
        text = f.read()
    lap("read")

    quantity, price, ns = [], [], []
    name_hash = 14695981039346656037
    groups = {}
    lines = iter(text.split("\n"))
    next(lines)
    for line in lines:
        if not line:
            continue
        _, name, category, q, p, n = line.split(",")
        for b in name.encode():
            name_hash = ((name_hash ^ b) * 1099511628211) & MASK
        q, p = int(q), float(p)
        quantity.append(q)
        price.append(p)
        ns.append(int(n))
        g = groups.get(category)
        if g is None:
            g = groups[category] = [0, 0.0]
        g[0] += 1
        g[1] += q * p
    lap("parse")
    rows = len(price)
    print(f"rows                {rows}")
    print(f"bytes               {size}")

    total_quantity = sum(quantity)
    low, high, total, revenue = price[0], price[0], 0.0, 0.0
    for i, p in enumerate(price):
        if p < low:
            low = p
        if p > high:
            high = p
        total += p
        revenue += quantity[i] * p
    lap("sums")
    print(f"total quantity      {total_quantity}")
    print(f"price min max mean  {low:.2f} {high:.2f} {total / rows:.4f}")
    print(f"revenue             {revenue:.2f}")

    for name in sorted(groups, key=lambda k: -groups[k][1])[:3]:
        print(f"category            {name} {groups[name][0]} {groups[name][1]:.2f}")
    lap("groups")

    ordered = sorted(price)
    lap("sort")
    print(f"median p99 price    {ordered[rows // 2]:.2f} {ordered[rows * 99 // 100]:.2f}")

    fib_sum = 0
    for n in ns:
        fib_sum += fib(n)
    lap("fibonacci")
    print(f"fibonacci sum       {signed(fib_sum)}")
    print(f"fib_recursive(35)   {fib_recursive(35)}")
    lap("recursion")
    print(f"name hash           {name_hash}")

    serial = dot(quantity, ns, 0, rows)
    with ThreadPoolExecutor(4) as pool:
        parts = [pool.submit(dot, quantity, ns, rows * k // 4, rows * (k + 1) // 4) for k in range(4)]
        parallel = sum(p.result() for p in parts)
    lap("threads")
    print(f"products            {serial} {'threads agree' if parallel == serial else 'THREADS DISAGREE'}")

    os.remove(path)
    if not quiet:
        print("\nphase          ms")
        for name, ms in laps:
            print(f"{name:<12}{ms:>5}")
        print(f"total       {int((time.monotonic() - started) * 1000):>5}")
        peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        print(f"peak memory {(peak if sys.platform == 'darwin' else peak * 1024) // 1048576:>5} MB")


main()
