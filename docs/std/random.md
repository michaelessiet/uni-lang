# `random`

Random numbers. Written in Uni ([`compiler/std/random.uni`](../../compiler/std/random.uni)).
The module functions use a generator seeded from the operating system, one per thread. A
`Rng` made with `random.seeded(n)` gives the same numbers on every run, for tests and
simulations. Neither is for secrets: use [`crypto.random_bytes`](crypto.md) for keys and
tokens.

```uni
import random

fn main() {
    const die = random.int(1, 7)            // 1 to 6
    print(die >= 1 && die <= 6)
    print(random.float() < 1.0)

    var cards: List<i64> = [1, 2, 3, 4, 5]
    random.shuffle(mut cards)
    print(cards.len)

    var rng = random.seeded(42)             // the same numbers on every run
    var again = random.seeded(42)
    print(rng.int(0, 100) == again.int(0, 100))
}
```

```
true
true
5
true
```

## Functions

| Function | Gives |
|---|---|
| `random.int(lo: i64, hi: i64): i64` | A whole number from `lo` up to but not including `hi`; `lo` must be less than `hi` |
| `random.float(): f64` | A number from 0 up to but not including 1 |
| `random.coin(): bool` | `true` or `false`, each half the time |
| `random.shuffle(mut items: List<T>)` | Puts a list in a random order |
| `random.seeded(seed: u64): Rng` | A generator that gives the same numbers for the same seed |
| `random.new(): Rng` | A generator seeded from the operating system |

## `Rng`

A xoshiro256** generator. Its methods change its state, so it must be a `var`.

| Method | Gives |
|---|---|
| `rng.int(lo, hi): i64` | As `random.int` |
| `rng.float(): f64` | As `random.float` |
| `rng.coin(): bool` | As `random.coin` |
| `rng.next_u64(): u64` | The next 64 random bits |

`int` picks without bias: it draws again rather than favour some numbers. Nothing here
fails or blocks; `random.int(5, 5)` is a failed `assert` in a debug build.
