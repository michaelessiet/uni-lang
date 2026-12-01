# Proposal: `Once` and lazily initialised constants

**Status: deferred, not needed for 1.0.** Nothing here is built. Uni 1.0 has neither a `Once`
type nor a global worked out on first use; this page says why, what to write instead, and what
a later design would look like.

## Why there is no `Once`

`Once` exists in Go, Rust and C (`pthread_once`) to guard the initialisation of a mutable
global. Uni has no mutable globals: top-level constants are known at compile time (E0120), and
state that changes is created in `main` and handed to whatever needs it, as a `shared` handle,
a `Mutex`, a `Channel` or a field of a struct that holds them (SPEC.md section 21). So there is
no global for a `Once` to guard.

What remains is a value made on first use and then shared, such as a configuration file read
the first time a request needs it, or a connection made only if it is used. That is a `Mutex`
holding an optional, and a function that fills it in through a `mut` parameter. The mutex is
held while the function runs, so callers on other threads wait for the first one, and the
value is made once:

```uni
struct Config {
    port: i64
}

fn load_config(): Config {
    print("loading")
    return Config { port: 8080 }
}

fn ensure(mut slot: Config?) {
    if slot == None {
        slot = Some(load_config())
    }
}

fn main() {
    const config = Mutex<Config?>.new(None)
    var threads: List<Task<i64>> = []
    for _ in 0..4 {
        const c = config
        threads.push(spawn(() => {
            ensure(mut c.lock())
            return c.lock()?.port ?? 0
        }))
    }
    while const t = threads.pop() {
        print(t.wait())
    }
}
```

This prints `loading` once and `8080` four times. Where the lock on every read matters, an
`Atomic<bool>` set after the value is filled in lets readers skip it, since atomics are
sequentially consistent; for data that is read far more than it is written, an `RwLock<T?>`
with `read()` for the common case does the same job.

A `sync.Once` type written over these would save two lines and add a second way to do the same
thing (SPEC.md section 1, rule 2), so the standard library does not have one.

## A later design: `lazy const`

If programs show that passing such values around is a real burden, the smallest addition that
fits the design rules is a top-level constant worked out the first time it is read:

```uni,ignore
lazy const TIMEZONES: Map<String, Zone> = date.load_zones("/usr/share/zoneinfo")
```

- The value is immutable once made, so readers need no lock, and its type must be safe to send
  to another thread (E0706), since any thread may read it.
- The first read on any thread runs the initialiser; reads that arrive meanwhile wait for it.
  Every later read is one atomic load and a branch. This is the visible cost the word `lazy`
  names (section 1, rule 1).
- The initialiser cannot be `@blocking`, `async` or return a `Result`: a read of a constant
  cannot fail or wait on I/O without saying so where it is read. A value that can fail stays in
  `main`, where its error can be handled.

Open questions, to settle before it goes into SPEC.md:

- What happens when an initialiser panics: is the constant left unmade, so the next read tries
  again, or does every later read panic too?
- `uni dev` replaces code while a program runs: is a lazy constant made again when its
  initialiser changes, and what of threads reading the old value?
- Whether an initialiser may read another lazy constant, and how a cycle between two is
  reported (at compile time where it can be seen, as a panic otherwise).
