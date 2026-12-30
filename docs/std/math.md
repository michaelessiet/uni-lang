# `math`

Floating-point functions and constants. Built into the compiler, so each call is a C function
itself. The results are the same to the last bit on every system.

```uni
import math

fn main() {
    const r = 2.0
    print("area {math.PI * math.pow(r, 2.0):.3}")
    print("{math.sqrt(2.0):.4} {math.abs(-3.5)} {math.floor(2.7)} {math.ceil(2.1)} {math.round(2.5)}")
    print("{math.sin(math.PI / 2.0)} {math.cos(0.0)} {math.exp(1.0) == math.E} {math.ln(math.E)}")
    print("{math.atan2(1.0, 1.0) == math.PI / 4.0} {math.atan2(0.0, -1.0) == math.PI}")
    print("{math.min(3.0, 4.0)} {math.max(3.0, 4.0)} {math.TAU / 2.0 == math.PI} {math.INF > 1e300}")
    const small: f32 = 9.0
    print(math.sqrt(small))
    const n = 12
    print("{math.min(n, 10)} {math.max(0, n - 20)} {math.clamp(n, 0, 9)}")
}
```

```
area 12.566
1.4142 3.5 2.0 3.0 3.0
1.0 1.0 true 1.0
true true
3.0 4.0 true true
3.0
10 0 9
```

## Functions

Each works on `f64`, or on `f32` when its first argument is an `f32`. Integers are not
converted for you: write `math.sqrt(n as f64)`. `min`, `max` and `clamp` also work on integers:
the type is that of the first argument that is not written as a number, so `math.max(0, n)` is
an `i64` when `n` is one, and the arguments must all be of it.

| Function | Gives |
|---|---|
| `math.sqrt(x)` | The square root |
| `math.abs(x)` | The absolute value |
| `math.floor(x)`, `math.ceil(x)` | Rounded down, rounded up |
| `math.round(x)` | Rounded to the nearest, halves away from zero |
| `math.pow(x, y)` | `x` to the power `y` |
| `math.exp(x)`, `math.ln(x)` | e to the power `x`; the natural logarithm |
| `math.sin(x)`, `math.cos(x)`, `math.tan(x)` | In radians |
| `math.atan2(y, x)` | The angle of the point `x`, `y` from the positive x axis, in radians from -π to π |
| `math.min(a, b)`, `math.max(a, b)` | The smaller or larger of two numbers; -0.0 is smaller than 0.0, and a NaN gives the other value |
| `math.clamp(x, low, high)` | `x`, or `low` if it is under that, or `high` if it is over that; `low` where `low` is over `high` |

| Constant | Value |
|---|---|
| `math.PI` | π |
| `math.E` | e |
| `math.TAU` | 2π |
| `math.INF` | Positive infinity |

None of these fail or block. As in C, `math.sqrt(-1.0)` is NaN, not an error.

`sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow` are uni's own copies rather than the system's,
because each C library rounds the last bit its own way
([0039](../decisions/0039-same-maths.md)). `import c "math.h"` still reaches the system's.
