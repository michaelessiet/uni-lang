# Uni Language Specification

Version 0.2. This file is the single reference for the language. It is
kept short enough to be given to a model as context in full. What it promises
not to change, and how it changes, is in [docs/stability.md](docs/stability.md).

Each section carries a status tag:

- **[core]** built in the minimal compiler and core-language milestones.
- **[std]** standard library surface, built with the standard library milestone.
- **[later]** designed here, scheduled after the standard library.
- **[draft]** direction agreed, details still open. No section is a draft
  now: directions not yet decided are proposals in
  [docs/proposals/](docs/proposals/), outside this specification.

## 1. Design rules

These rules decide every other question in this document.

1. **C parity.** A release build must be as fast as, and use no more memory
   than, hand-written C doing the same job. A feature with a hidden runtime or
   memory cost is not allowed; a feature with a cost must be visible in the
   source (section 16).
2. **Readable by models and reviewers.** One way to do each thing. No macros,
   no implicit numeric conversions, no operator overloading, no exceptions,
   no null outside `unsafe`, no hidden control flow.
3. **Familiar surface.** Braces, `const`/`var`, `fn`, type annotations after a
   colon, and `=>` arrows, so that TypeScript, Rust and Python habits carry
   over.
4. **Local reasoning.** A function signature states what the function may
   modify (`mut`), what it takes ownership of (`own`), and whether it can fail
   (`Result`). Mutation is also visible at the call site.
5. **Errors that fix themselves.** Every compiler error names one problem,
   points at every relevant location, and carries an exact edit when one
   exists (section 18).
6. **Stable once written.** A program that compiles without warnings keeps
   compiling, and doing the same, with later compilers. A change that would
   break it waits for a new edition (section 12.1), and anything retired is
   deprecated first, with a warning and a `uni fix` (docs/stability.md).

## 2. A quick tour

```uni
import math

struct Point {
    x: f64
    y: f64

    fn distance_to(self, other: Point): f64 {
        const dx = self.x - other.x
        const dy = self.y - other.y
        return math.sqrt(dx * dx + dy * dy)
    }
}

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fn area(shape: Shape): f64 {
    return match shape {
        Circle(r) => math.PI * r * r
        Rect(w, h) => w * h
    }
}

fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16
}

fn main(): Result<void> {
    var total = 0.0
    for shape in [Shape.Circle(1.0), Shape.Rect(2.0, 3.0)] {
        total += area(shape)
    }
    print("total area: {total:.2}")
    print("port: {parse_port("8080")?}")
}
```

## 3. Lexical structure [core]

- Source files are UTF-8 and end in `.uni`. <!--§3/files-->
- Comments: `//` to end of line. There are no block comments. <!--§3/comments-->
- Names are made of ASCII letters, digits and `_`, and do not start with a
  digit. Other characters may appear in strings, characters and comments. <!--§3/identifiers-->
- Documentation comments: `///` lines right above a declaration document it;
  `//!` lines at the top of a file, before anything but blank lines and other
  comments, document the module. A blank line or a plain comment between the
  `///` lines and the declaration ends them, and `////` is a plain comment.
  Functions, structs, fields, enums, variants, interfaces and their methods,
  constants and type aliases take them. Their text, without the marker and one
  space after it, is Markdown: `uni doc` renders it, the language server shows
  it, and its ```` ```uni ```` blocks are doc tests (section 20). <!--§3/doc-comments-->

```uni
//! Shapes on a plane.

/// The area of a circle of radius `r`.
///
/// ```uni
/// assert shapes.area(1.0) > 3.14
/// ```
pub fn area(r: f64): f64 {
    return 3.14159 * r * r
}
```
- **Statements end at a newline.** There are no semicolons. A statement
  continues onto the next line only when:
  1. it is inside an unclosed `(` or `[`; or
  2. the line ends with a binary operator other than `>` and `>>` (a type
     such as `List<T>` may end a line), or with `=`, `,`, `.`, `:` or `=>`; or
  3. the next line starts with `.`, `??`, `&&` or `||`. <!--§3/newlines-->
- Inside `{ }` of a struct literal, map or set literal, enum body or `match`,
  entries are separated by a newline or a comma. <!--§3/entries-->
- **Names are checked by the compiler.** Types, enum variants and interfaces
  are `PascalCase`, and so may be constructors (section 9.2). Top-level
  constants are `UPPER_SNAKE_CASE`. Everything else is `snake_case`. A wrong
  case is an error with an automatic fix. <!--§3/names-->
- A name cannot be declared twice in one scope, and a local cannot shadow
  another local of the same function that is still in scope; once a block
  ends, its names may be used again. A local may take the name of a
  top-level item, which it hides until its block ends. `_` discards a value. <!--§3/declared-once-->

Keywords: <!--§3/keywords-->

```
any as assert async await break const continue defer else enum export extern
false fn for if implements import in interface match mut null own pub return
self shared struct test true type unsafe var void weak while
```

A keyword can still be the name of a method, a field or a part of an enum
variant, because those are only ever written after a dot or before a colon:
`fn any(self, ...)`, `token.type`, `Token { type: "name" }`. Variables,
parameters and functions outside a type cannot be named with a keyword. <!--§3/keyword-members-->

Literals: <!--info-->

| Kind | Examples | Notes |
|---|---|---|
| Integer | `42`, `1_000_000`, `0xFF`, `0o17`, `0b1010` | Type comes from context, otherwise `i64`. `_` between digits is ignored <!--§3/int-literal--> |
| Float | `3.14`, `1e-9`, `2.0` | Type comes from context, otherwise `f64`. A literal too large for its type, such as `1e400`, is an error (E0105), not infinity <!--§3/float-literal--> |
| Bool | `true`, `false` | <!--§3/bool-literal--> |
| Char | `'a'`, `'\n'`, `'é'` | A Unicode scalar value, 32 bits. An ASCII literal is a `u8` where the context asks for one: `text[i] == ' '` <!--§3/char-literal--> |
| String | `"hello {name}"` | Interpolation with `{expr}` or `{expr:format}`; `\{` is a literal brace <!--§3/string-literal--> |
| Multi-line string | `"""` on its own line, as below | The same escapes and interpolation <!--§3/multiline-string--> |
| C string | `c"hello"` | NUL-terminated `*u8`, for C interop; no interpolation <!--§3/c-string--> |

Escapes are the same in strings and characters: `\n`, `\t`, `\r`, `\0`,
`\\`, `\"`, `\'`, `\{`, `\}`, and `\u{1F600}` for any Unicode scalar value
in hexadecimal. Any other `\` is an error that lists them. <!--§3/escapes-->

An interpolated expression may be any expression, braces included:
`"{if ok { "yes" } else { "no" }}"`. <!--§3/interpolation--> An interpolation of a number alone,
as in `"\\d{4}"`, is warning W0001 (section 18): it writes `4` and drops
the braces, which a regular expression or template meant to keep; write
`\{4\}` for the braces. <!--§3/w0001--> Format specs: `.N` fixed
decimals, `N` or `>N` minimum width (right-aligned), `<N` left-aligned, `0N`
zero-padded, `x` hexadecimal. They combine in that order, as in `{x:<8.2}`
and `{n:08x}`. Fixed decimals round to the nearest, as C's
`printf` does. <!--§3/format-spec-->

A multi-line string starts with `"""` at the end of a line and ends with
`"""` on a line of its own. Its text is the lines in between. The indentation
of the closing line is removed from every line, so the text can be indented
with the code around it, and the last line break is not part of it: <!--§3/multiline-layout-->

```uni
fn usage(name: str): String {
    return """
        usage: {name} [options] FILE

          -q    say nothing
        """
}
```

Here the text starts with `usage` and ends with `nothing`. Every line must
start with the closing line's indentation, except lines of only spaces, which
become empty lines. Inside, `"` and `""` need no escape, and `\"""` writes
three quotes. Escapes and interpolation work as in other strings; an
interpolation stays on one line. C strings are written on one line. <!--§3/multiline-indent-->

## 4. Types [core]

| Type | Meaning <!--§4/types--> |
|---|---|
| `i8 i16 i32 i64`, `u8 u16 u32 u64` | Integers. Lengths and indexes are always `i64` |
| `f32 f64` | IEEE floats |
| `bool`, `char`, `void` | |
| `String` | Owned, growable UTF-8 text |
| `str` | View of UTF-8 text (pointer and length). The borrowed form of `String` |
| `[T; N]` | Fixed array of `N` values, stored inline |
| `[T]` | View of consecutive `T` values. The borrowed form of arrays and `List<T>` |
| `List<T>`, `Map<K, V>`, `Set<T>` | Owned collections |
| `Box<T>` | Owned single heap value; needed for recursive types. It stands for the value inside it: see **Boxes** below |
| `(A, B)` | Tuple; fields are `.0`, `.1` |
| `T?` | Optional: `Some(value)` or `None` |
| `Result<T>`, `Result<T, E>` | Success or error (section 9) |
| `fn(A, B): R`, `fn(mut A, own B)` | Function or closure; a parameter may be `mut` or `own`, as a function's (section 8.2) |
| `shared T`, `shared mut T`, `weak T`, `weak mut T` | Reference-counted handles (section 10.5) |
| `any Interface` | A value of unknown concrete type behind a method table |
| `*T` | Raw pointer; usable only inside `unsafe` |

`type Name = Other` declares an alias: the two names are the same type, and the
alias can be used anywhere the type can, including literals (`Scores { "a": 1 }`)
and static calls. An alias may take type parameters: `type Pair<T> = (T, T)`. <!--§4/alias-->

**Boxes.** A `Box<T>` has one owner and no identity of its own, so wherever
it is used for what it holds, it reaches through to the `T`, at the cost of
one pointer load: <!--§4/boxes-->

- fields and methods: `b.x`, `b.area()`; <!--§4/box-members-->
- operators read the value: `b + 1`, `-b`, `b < c`, `b == 41`, `b as f64`; <!--§4/box-operators-->
- patterns look inside it: `Leaf` and `Node(v, Leaf, _)` match a
  `Box<Tree>` by the tree it holds (section 9.2). A name or `_` stands for
  the box itself; <!--§4/box-patterns-->
- `b.*` is the value itself, a place like a field: `print(b.*)`,
  `b.* = Point { x: 0.0, y: 0.0 }`, `b.* += 1`. A compound assignment needs
  it, since `b += 1` would change the box (E0104, with the fix); <!--§4/box-deref-->
- it converts to `T` where a `T` is wanted, as a view: `const p: Point = b`,
  `area(b)`. <!--§4/box-converts-->

Taking the value out moves it, as for a field (section 10.2):
`consume(b.*)` frees the box and leaves `b` moved. A `Box<any I>` is reached
only through its methods. <!--§4/box-move-out-->

**Literal typing.** A literal takes the type its context requires and is
rejected if it does not fit: `var x: u8 = 200` is fine, `var x: u8 = 300` is an
error. With no context, integers are `i64`, floats are `f64`, strings are `str`
and `[a, b, c]` is a fixed array. A string literal may become a `String` and a
list literal may become a `List<T>` when the context asks for one; a `String`
made from a literal points at static data and does not allocate. <!--§4/literal-typing-->
A `match` arm or an `if` branch made only of number literals, as `(6 & 15) * 2`
or `if c { 1 } else { 2 }`, takes its type from the other arms or branches:
in `match x { 0 => (6 & 15) * 2, _ => small }` with `small` a `u8`, both
arms are `u8`. <!--§4/literal-arms-->

An integer literal where an `f32` or `f64` is expected is a literal of that
type: `const x: f64 = 1`, `scale(v, 2)`, `x * 2` and `x > 0` with `x` an `f64`,
the elements of a `List<f64>`, a field, a default, a returned value. It must be
exact in the type, or it is an error (E0105): `f64` holds every integer up to
2^53 exactly and `f32` every one up to 2^24, and a larger one only when it has
no more significant bits than that, as 2^60. This is the literal's type, not a
conversion: `const n = 12` is an `i64`, and an `i64` value becomes a float only
with `as`. The literal operands of an operator take the type together, so with
`x` an `f64`, `7 / 2 * x` divides `7.0` by `2.0`. <!--§4/int-as-float-->

**Conversions.** There are no implicit numeric conversions. `value as T`
converts between numeric types, and between integers and `char`; nothing else
(`true as i64` is E0104). A float becomes an integer by truncating toward
zero, and an integer becomes a float rounded to the nearest. A value the
target type cannot hold (`300 as u8`, `-1 as u64`, a float out of range or
NaN, a number that is not a Unicode scalar value as `char`) is a bug
(section 15), and an error when the value is a constant. <!--§4/as-->

These are the only implicit conversions: <!--info-->

- an owner to its borrowed form when passed to a function (`String` to `str`,
  `List<T>` or `[T; N]` to `[T]`, `Box<T>`, `shared T` or `shared mut T` to
  `T`), and a list, array or slice of `String` to `[str]` (or of `List<T>` to
  `[[T]]`). A `String` and a `str` are laid out differently, so for the last
  the call gets an array of the elements' views, made when the argument is
  worked out and freed when the statement ends; <!--§4/implicit-->
- a `T` to `T?` or `Result<T>`, and an error value to `Result<T, E>`; <!--§4/implicit-optional-->
- `Box<T>` to `Box<any I>` when `T` implements `I`. <!--§4/implicit-any-->

**Plain types** are numbers, `bool`, `char`, raw pointers, and structs, enums,
tuples and fixed arrays made only of plain types. Plain values are copied on
assignment, exactly as in C. <!--§4/plain-types-->

## 5. Bindings [core]

```uni
const name = "Ada"          // immutable
var score = 40              // mutable
var small: u8 = 200         // explicit type
const (q, r) = divmod(17, 5)
mut first = lists[0]        // a name for a place, changed in place (section 10.3)
```

- `const` is **deep**: nothing reachable through a `const` binding can be
  modified. You cannot push onto a `const` list or assign a field of a `const`
  struct. The only exceptions are `shared mut` handles and raw pointers, whose
  mutability is part of their type. <!--§5/const-deep-->
- `var` allows reassignment and modification. <!--§5/var-->
- `mut` names a place that already exists (a variable, a field, an element or a
  map entry) so that it can be changed where it is: `first.push(x)` changes
  `lists[0]`, and `first = []` replaces it. It is a mutable view (section 10.3). <!--§5/mut-->
- `let` does not exist; writing it is an error that offers `const` and `var`. <!--§5/let-->
- Top-level bindings must be `const` with a value known at compile time
  (E0120). There are no mutable globals. A constant is a number, `bool`,
  `char` or `str`, or a tuple or fixed array of these, and may be worked out
  from literals and other constants with operators and `as`:
  `const NAMES: [str; 3] = ["ana", "ben", "cy"]`. An array literal made only
  of literals, a constant's or one written directly where a slice is
  expected, is static data, so a slice of it may be returned:
  `fn names(): [str] { return NAMES }`, `return [1.0, 2.0]`. A local variable
  holding an array is the function's own value, whose slice cannot be
  returned (E0304). <!--§5/top-level-->

## 6. Expressions and operators [core]

Precedence, highest first. Binary operators of one level group to the left,
`a - b - c` being `(a - b) - c`, except `??`, which groups to the right:
`a ?? b ?? c` is `a ?? (b ?? c)`. <!--info-->

| Level | Operators <!--§6/precedence--> |
|---|---|
| 1 | call `f(x)`, index `a[i]`, field `a.b`, propagate `x?`, unwrap `x!`, dereference `p.*` (a raw pointer or a box) |
| 2 | unary `-x`, `!x`, `~x`, `&x` (address-of, `unsafe` only) |
| 3 | `as` |
| 4 | `*  /  %  *%` |
| 5 | `+  -  +%  -%` |
| 6 | `<<  >>` |
| 7 | `&` |
| 8 | `^` |
| 9 | `\|` |
| 10 | `..` (exclusive range), `..=` (inclusive range) |
| 11 | `==  !=  <  <=  >  >=` (cannot be chained) |
| 12 | `&&` |
| 13 | `\|\|` |
| 14 | `??` (default for `None` or an error) |

- Integer `/` truncates toward zero and `%` is the remainder, as in C. <!--§6/int-div-->
- `+%`, `-%` and `*%` wrap on overflow. The plain operators treat overflow as a
  bug (section 15), and so do `MIN / -1` and `MIN % -1` of a signed type. <!--§6/wrapping-->
- `<<` keeps the bits that fit: `-1 << 3` is `-8`, and bits shifted past the
  top are lost. `>>` of a signed value copies its sign bit (`-16 >> 2` is
  `-4`); of an unsigned one it shifts in zeros. The amount may be of any
  integer type. A shift by a negative amount or by the type's width or more
  is a bug. <!--§6/shifts-->
- Arithmetic whose operands are all constants (literals and top-level
  constants) is worked out by the compiler, and an overflow, a division by
  zero or a shift out of range in it is an error (E0105), not a bug at run
  time: `const LIMIT: u8 = 250 + 10` does not compile. <!--§6/constant-folding-->
- Floating-point arithmetic is evaluated exactly as written: operations are
  never reordered or fused. `@reorder` (section 14) lifts this for one
  function. <!--§6/float-exact-->
- Operands, arguments and the parts of a tuple or list literal are worked out
  from left to right, whatever the C compiler: in `pair(i, next(mut i))`, `i`
  is read before `next` changes it. `&&`, `||` and `??` work out their
  right side only when it is needed. <!--§6/evaluation-order-->
- Named fields and arguments are worked out in the order they are written,
  whatever order they are declared in: the fields of a struct literal, the
  fields of a variant given by name, and arguments passed by name. As with
  any call, a method's receiver comes first. Those left to their defaults
  are worked out after the written ones, in the order they are declared. `Pair { b: next(), a: next() }` and `pair(b: next(), a: next())`
  call `next` for `b` first. The value made, or the arguments the function
  is given, are the same whatever the order. A named field or argument may
  not use what one written before it moved: with `size` declared first,
  `Named { name: n, size: n.len }` and `named(name: n, size: n.len)` are
  errors (E0301), and `Named { size: n.len, name: n }` is not. <!--§6/named-order-->
- `==` and `!=` compare structurally and work on any type whose parts are
  comparable: numbers by value (floats as IEEE, so a NaN is not equal to
  itself and `0.0 == -0.0`), text byte by byte, arrays, lists, slices and
  tuples element by element, structs field by field (private fields too),
  enums by variant and then payload, optionals and `Result`s by side and
  value, and a `Box` or a `shared` handle by the value it holds (`same(a, b)`
  asks whether two handles are one object). Raw pointers compare by address.
  Functions, tasks, maps, sets, `any I`, `weak` handles, mutexes and channels
  cannot be compared (E0104). <!--§6/equality-->
- `<` and friends require the `Ord` interface: numbers, `bool` (`false <
  true`), `char`, text (byte by byte), and lists, arrays, slices and tuples
  (element by element, a shorter prefix first), optionals (`None` first),
  boxes and handles of ordered types; a struct compares its fields in the
  order they are declared, and an enum its variants in the order they are
  declared, then their payloads. `Result` is not ordered. <!--§6/ordering-->
- An operand that is a `Box<T>` stands for the `T` inside it (section 4):
  `count + 1` with `count: Box<i64>`, and `a == b` compares what two boxes
  hold. <!--§6/box-operands-->
- `await` (section 21) applies to the calls, fields and indexing after it, and
  `?` and `!` apply to its result: `await fetch(url)?` is `(await fetch(url))?`. <!--§6/await-precedence-->
- Strings are built with interpolation, not `+`. <!--§6/strings-->
- `if` and `match` can be used as expressions. Each branch is then a single
  expression: `const sign = if n < 0 { -1 } else { 1 }`. So can `if const`,
  with the name bound in its first branch:
  `const shown = if const age = ages.get("ana") { "{age}" } else { "unknown" }`. <!--§6/if-match-values-->
- Assignment (`=`, `+=`, `-=`, `*=`, `/=`, `%=`, and the bitwise forms) is a
  statement, not an expression. There is no `++`. The value is worked out
  before the place it is assigned to, the index or key of the place included,
  so `lists[0][1] = refill(mut lists)` writes into the list as `refill` left
  it. <!--§6/assignment-->

## 7. Statements and control flow [core]

The statements that direct control: <!--§7/forms-->

```uni
if n % 15 == 0 {
    print("FizzBuzz")
} else if n % 3 == 0 {
    print("Fizz")
} else {
    print(n)
}

while n != 1 {
    n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
}

for i in 0..10 { }              // 0 to 9
for i in 1..=10 { }             // 1 to 10
for j in (0..100).step(5) { }   // 0, 5, 10, ...
for item in items { }           // each element, as a read-only view
for i, item in items { }        // index and element
for key, value in ages { }      // map entries, in insertion order
for word in text.split(" ") { } // the values of an iterator chain
for (i, word) in words.iter().enumerate() { }   // a tuple, split into names
for mut x in items { x *= 2 }   // elements, modifiable in place

if const age = ages.get("ana") {    // runs only when the optional has a value
    print(age)
}

while const task = tasks.pop() {    // repeats until the optional is `None`
    await task
}

defer file.close()              // runs when the enclosing block exits
```

- `match` (section 9.2) is a statement or a value; an arm may carry a guard,
  `Some(n) if n > 10 => ...`. <!--§7/match-guard-->
- `break` and `continue` apply to the innermost loop. <!--§7/break-continue-->
- A range `a..b` runs from `a` up to but not including `b`, `a..=b` up to
  and including `b`, and `.step(n)` goes by `n`, which must be positive (a
  bug otherwise, checked in debug builds). An empty range runs no pass, and a
  range never wraps around: `250..=255` of `u8` runs six passes. <!--§7/ranges-->
- `return` is always explicit. A function with no return type returns `void`.
  A function returning `void` or `Result<void>` may end without a `return`.
  So may a function whose last statement is a `match` or `if`/`else` that
  returns in every branch. Any other function that can reach its end is
  E0402. <!--§7/return-->
- In the header of `if`, `while`, `for` and `match`, a `{` always opens the
  body. Wrap a struct literal or a trailing-block call in parentheses there. <!--§7/header-brace-->
- `defer expr` runs `expr` whenever the enclosing block exits: at its end,
  and on `return`, `break`, `continue` and `?` out of it, and when a task is
  cancelled. Deferred expressions and the drops of values declared in the
  block run in reverse order of declaration, after a `return` value has been
  computed. A deferred expression cannot use `?` (E0406) or `await`. What it
  moves is moved when it runs, so `defer conn.close()` with `close(own self)`
  leaves `conn` usable until the block ends; moving `conn` elsewhere after the
  `defer` is E0301. <!--§7/defer-->
- `assert condition` stops the program if the condition is false. It is
  checked in debug builds and in tests, and removed in release builds,
  condition and all. What it writes names the part that was false when the
  condition is several joined with `&&`, and shows both sides of a comparison,
  strings in quotes and long values from where they differ. Each side is
  worked out once. Outside a `test` function, a condition that calls
  something given a place as `mut` (a mutating method such as `pop`
  included), or that awaits, warns (W0005), since the two builds would then
  do different things; the fix works the condition out in a `const` first. <!--§7/assert-->
- `panic("message")` stops the program in every build, writing the message
  and its place to standard error, with exit status 101. So does every other
  panic (an index out of bounds, `opt!` on `None`, a trap of section 15),
  except one that fails a single request, as the next item says. <!--§7/panic-->
- A panic in a handler that an HTTP server's `serve`, `run` or `handle_one`
  calls (section 13), WebSocket handlers and middleware included, in a task
  the handler started (or one those started), or in a function either calls,
  fails that request alone while the request is being answered. Its message
  and place go to standard error as for any panic; the client gets status 500
  with a body that does not show the message, and its connection closes; the
  server goes on answering the others. The async function the panic happened
  in, and the calls it was making, stop where they are: their deferred
  expressions do not run and what their variables hold is never dropped nor
  freed, but the locks they took are released and the `shared mut` places
  their calls held are let go. What they were changing stays as far as they
  got, in a value behind a `Mutex` too. The handler's task, if the panic was
  not in it, is cancelled as `cancel()` cancels a task, with the tasks it
  holds, so what they hold is dropped; a task that only the stopped function
  held runs on to its end. A task that a panic stopped has no value: awaiting
  it is a panic. A panic still ends the program in blocking code the handler
  runs with `spawn` (it runs on another thread), in a `drop`, in a function C
  called (section 14), while a cancelled task frees what it holds, in a task
  the handler left running after its request was answered, and in `uni test`,
  where it fails the test as before. A bug a release build does not check
  (section 15) is not a panic there. <!--§7/panic-request-->

## 8. Functions [core]

```uni
fn add(a: i64, b: i64): i64 {
    return a + b
}

fn greet(name: str, greeting: str = "Hello", excited: bool = false): String {
    const mark = if excited { "!" } else { "." }
    return "{greeting}, {name}{mark}"
}

greet("Ada")
greet("Grace", greeting: "Welcome")     // any argument may be passed by name
```

Parameter and return types are always written. Local types are inferred. <!--§8/signatures-->

A parameter may have a default value, and any argument may be passed by name;
the arguments without a name come first, in order. A default is worked out at
each call that leaves its argument out, in the scope where the function is
declared, so it cannot name another parameter. <!--§8/defaults-->

A named function is a value of a `fn` type wherever one is expected:
`list.sort_by(shorter)`, `items.iter().map(double)`, `const f = double`. Its
`mut` and `own` parameters are parameters of the same mode in its type:
`fn bump(mut n: i64)` is a `fn(mut i64)` (section 8.2). A generic function
takes its type arguments from the expected type
(`const id: fn(str): str = identity`). An `async fn` is a value of type
`fn(A): Task<R>`: calling the value starts the task, with copies of its
arguments, as a call would (section 21). Extern and `@blocking` functions,
functions that return a view, and async functions with `mut` or `own`
parameters or with arguments they cannot copy cannot be used this way (E0139);
wrap the call in a closure instead. <!--§8/fn-values-->

A method or another function of a type is a value written after the type's
name: `on_click: Counter.increment`, `items.iter().map(Shape.area)`. A method
is a function whose first parameter is its receiver, so a `mut self` method
with no other parameters is a `fn(mut Counter)`, and `fn add(mut self, own
line: String)` a `fn(mut Log, own String)`. A generic type's arguments are
written, `Stack<i64>.clear`, or come from the expected type, as a generic
function's do. <!--§8/method-values-->

### 8.1 Parameter modes

| Written | Meaning | At the call site <!--§8.1/modes--> |
|---|---|---|
| `x: T` | Read-only. The function may read `x` but not modify or keep it | `f(x)` |
| `mut x: T` | The function may modify the caller's value in place | `f(mut x)` |
| `own x: T` | The function takes ownership; the caller can no longer use `x` | `f(x)` |

- Plain values are copied in all three modes, so `own` only matters for types
  that own memory. The copy is made when the arguments are worked out, so a
  plain value may be passed beside a `mut` argument it comes from:
  `place(mut grid, grid)` gives the function the grid as it was. <!--§8.1/plain-copied-->
- `mut` must be written at the call site so that mutation is visible to a
  reviewer (E0202). `own` needs no marker because using the value afterwards
  is a compile error. <!--§8.1/call-site-->
- Two `mut` arguments, or a `mut` argument and any other argument that is not
  copied, may not overlap (E0208). This is what lets the compiler tell the C
  compiler that pointers do not alias. Different fields of one value do not
  overlap, so `self.tree.compute(mut self.texts)` is fine; a field and a part
  of it do, and so do two elements of one list and two places reached through
  `shared` handles, which may be one object. <!--§8.1/no-overlap-->
- Methods take `self`, `mut self` or `own self` as their first parameter. A
  method call needs no marker on the receiver; a `mut self` method requires the
  receiver to be a `var` (E0201). <!--§8.1/methods-->

### 8.2 Closures

```uni
const squared = apply_twice(3, (x) => x * x)

const doubled = numbers.iter().map((n) => n * 2).to_list()

repeat(3) {                 // trailing block: a closure passed as the last argument
    total += 2
}
```

- `(params) => expression` or `(params) => { statements }`. Parameter types are
  inferred from the expected function type, or written `(x: i64) => ...`. Without an
  expected type, the closure returns the type of its body or of its first `return`. A `?`
  in it makes that a `Result` with the error `?` passes on (or an optional), and a plain
  value returned then is its success value: `(t: str) => i64.parse(t)? + 1`
  returns `Result<i64>`, and a body that returns nothing, `Result<void>`. <!--§8.2/syntax-->
- A closure passed to a generic function or method is checked after the other arguments,
  with the parameter types they have told. A type parameter that appears only in the
  closure's result is told by what the closure returns: with
  `fn transaction<T>(own body: fn(Tx): Task<Result<T>>): Result<T>`,
  `db.transaction(async (tx) => { ... return id })` makes `T` the type of `id`. An expected
  `Result` or optional of a type still unknown is taken as a `?` would make it: a plain value
  returned is its success value, and a body that returns only errors or nothing makes it
  `Result<void>`. Among the closures, those whose parameters wait on a type parameter come
  after those that can tell it, by a parameter's written type or by what they return:
  `apply(use: (x) => "{x}", make: (n) => n * 2)` with `fn apply<T>(own use: fn(T): String,
  own make: fn(i64): T)` makes `T` an `i64` from `make` first. <!--§8.2/closure-order--> Where
  nothing tells a parameter's type, write it, `(x: i64) => ...`, or write the type arguments
  out (E0107). <!--§8.2/generic-inference-->
- A `fn` type's parameters may be `mut` or `own`, as a function's are:
  `fn(mut Counter)`, `fn(mut App, own String): bool`. The modes are part of the
  type, and a call through the value follows them as a call to a named function
  does (section 8.1): `handler(mut app)`, with `mut` written at the call
  (E0202), no overlap with the other arguments (E0208), and an `own` argument
  moved. As for a named function, a `mut` argument is passed by address and an
  `own` one moved. A `void` parameter is no parameter: `fn(void)` is `fn()`, so
  a generic `fn(T)` with `T` as `void` is called with no arguments. <!--§8.2/fn-modes-->
- A closure parameter is written `mut app` or `own x`, as at call sites, or with
  a type, `mut app: Counter`. With no `fn` type expected, the closure's type has
  the modes written. Where one is expected, the closure has its modes, and a
  parameter written `mut` or `own` must have that mode in it (E0215). One
  written without a mode is `own` where the type says `own`, as a moved argument
  needs no marker, and read-only where it says `mut`: a closure that changes
  nothing may be given a value to change, and one that changes it must say so
  with `mut`, as a call must (E0204, whose fix writes it). <!--§8.2/closure-modes-->
- A closure's body may be an assignment, as a `match` arm's may:
  `(mut app) => app.count += 1`. Where the expected result is `void`, an
  expression body's value is dropped, as an expression statement's is, so
  `(mut app) => app.items.remove(i)` is a `fn(mut App)`; a `Result` must still
  be used (E0117). <!--§8.2/closure-bodies-->
- A function or closure whose parameter is read-only may be used where a `fn`
  type gives that parameter as `mut` or `own`, since it changes and keeps
  nothing: `Counter.show`, a `fn(Counter)`, is a `fn(mut Counter)` where one is
  expected, and a value it is given to own is dropped when it returns. One that
  changes or keeps an argument is not a value of a type that lends it read-only,
  nor of one that gives it to keep rather than change, or to change rather than
  keep (E0215). A named function or a closure written there takes the expected
  modes; any other `fn` value is wrapped in a new one that calls it, which owns
  it where the new value is kept, and uses it in place for the length of a call
  it is passed to. <!--§8.2/fewer-rights-->
- If the last parameter of a function has type `fn()`, the call may pass it as
  a block after the argument list: `repeat(3) { ... }`, or `measure() { ... }` when
  there are no other arguments. The parentheses are always written, so that
  `Name { ... }` is a struct literal. `return` is not allowed inside a trailing
  block (E0405), nor in a closure given to an iterator method such as `map`,
  whose body becomes part of the chain's loop: there the body's last
  expression is its value. <!--§8.2/trailing-block-->
- **Children blocks.** If the last parameter of a function or method has type
  `List<T>`, in any mode, the block after the argument list is a *children
  block*: it stands for the list of the values its statements give, and fills
  that parameter whatever the arguments before it fill, by position or by
  name. A block after a call whose last parameter is a list was an error
  before, so this changes no program. <!--§8.2/children-block-->

  ```uni
  fn menu(title: str, own items: List<String>): Menu { ... }

  const file = menu("File") {
      "Open"
      if dirty { "Save" }
      for name in recent { "Open {name}" }
  }
  ```
- Each expression statement whose value is a `T` adds that value to the list,
  in the order the statements run. The value moves into the list, as a pushed
  value does, and a view used in it follows the rules of section 10. An
  expression of type `void` runs and adds nothing, as a `print` added while
  debugging does. A value of any other type is E0407. Where `T` is a type
  parameter that nothing else in the call tells, the first value tells it, so
  `List.of() { "a" }` is a `List<str>`; a block that then adds nothing is E0107. <!--§8.2/children-elements-->
- The bodies of `if`, `else`, `match` arms, `for` and `while` inside a children
  block are children blocks too, adding whatever their statements add, zero or
  more times. `break` and `continue` end loops inside the block; one that
  would leave it is E0405. `const`, `var` and `mut` declare names for the
  statements after them. A closure inside the block is an ordinary closure. <!--§8.2/children-control-->
- Assignments, `return`, `defer`, `select` and `await` are not allowed in a
  children block, nor in the expressions inside one (E0405): the block lists
  the elements of a list; it does not run as a function. A `?` in an element
  passes an error on from the enclosing function, as in any argument. <!--§8.2/children-refused-->
- The values are worked out in the order written (section 6). The list is
  made once, with room for the values written outside loops, and passed as the
  argument: the cost is the list, as for a list literal. `List.of() { ... }`
  gives the list itself (section 13). <!--§8.2/children-cost-->
- A closure passed to an ordinary parameter is **borrowed**: it may read and
  modify the variables around it, cannot be stored, and costs nothing. <!--§8.2/borrowed-->
- A closure that is returned, stored in a field or a variable, or passed to an
  `own` parameter is **owned**: every variable it uses is moved (or copied, if
  plain) into it when it is made. It cannot capture views. If it captures
  anything, it allocates once. <!--§8.2/owned-->
- An owned closure that reads a plain field of a variable around it, through
  fields of structs only, as `item.id` or `item.pos.x`, captures a copy of that
  field, made when the closure is made, and not the variable. So a handler made
  in `for item in self.items` may use `item.id`, although `item` is a view it
  could not keep, and `() => it.id + 1` leaves the rest of an owned `it` where
  it is. A field reached any other way (by a method, an index, through a box or
  a `shared` handle), or one that is not plain, is read through the variable,
  which the closure then captures under the rules above. A borrowed closure, and
  an async one, refer to the variable as before. <!--§8.2/field-copies-->
- An owned closure never changes what it captured (E0209). A change would go
  to its own copy, so `var n = 0; const bump = () => { n += 1 }` could never
  change `n`. And since calling a `fn` value changes nothing, any `fn` value
  may be called through a `const`, a read-only parameter or a `shared` handle,
  by any number of tasks; there is one `fn` type, not a second one for
  closures that change. (A `fn` value never moves to another thread, E0706:
  what it captured is hidden by its type.) State that lasts between calls is kept where its type
  says it can change: a `shared mut` value or a `Mutex` whose handle the
  closure captures, or a struct with a `mut self` method in place of the
  closure: <!--§8.2/owned-no-change-->

  ```uni
  fn counter(): fn(): i64 {
      const count = shared mut Count {}
      return () => {
          count.n += 1
          return count.n
      }
  }
  ```
- `async (params) => body` is a closure whose body may `await`; calling it
  starts a task (section 21). <!--§8.2/async-closure-->

### 8.3 Generic calls

`alloc<f32>(n)` and `List<i64>.new()` pass type arguments explicitly. `name<`
is read as a type-argument list when its contents are types and it is followed
by `(` or `.`. <!--§8.3/explicit-->

A method's own type arguments are written the same way, after its name:
`items.iter().map<f64>(half)`, `db.transaction<i64>(body)`,
`Holder<i64>.pair<String>(a, b)`. The type's own come from the value, or are
written after the type. A method without type parameters takes none (E0103). <!--§8.3/method-type-args-->

Type arguments may be left out when the arguments determine them:
`largest(scores)`, or `Box.new(value)`, which moves `value` into a new
`Box<T>`. A generic struct's literal takes them from the expected type or
from the values of its fields: `Holder { value: 20 }` is a `Holder<i64>`.
Where nothing tells them, they are written out (E0107). <!--§8.3/inferred-->

## 9. Structs, enums, optionals and errors [core]

### 9.1 Structs

```uni
struct Rect {
    top_left: Point
    width: f64 = 1.0            // default value
    height: f64 = 1.0

    fn area(self): f64 {
        return self.width * self.height
    }

    fn unit(): Rect {            // no `self`: called as Rect.unit()
        return Rect { top_left: Point { x: 0.0, y: 0.0 } }
    }
}
```

Fields and methods are declared together in the body. A field and a method
may have the same name: `c.count` reads the field and `c.count()` calls the
method, so a field that holds a function is then called as `(c.step)(x)`. A
literal must name every field that has no default. Fields and methods marked `pub` can be used
from other files (section 12). Structs are laid out exactly like the
equivalent C struct; a struct with `drop` has one more field, a `bool` after the
others (section 10.7). <!--§9.1/structs-->

`x.f(args)` calls the field `f` when the type of `x` has no method named `f`
and the field holds a function: a `fn` type, an `extern fn` type (in `unsafe`
code, as any call of one), or a `shared` handle or box of either. Calling a
function changes nothing (section 8.2), so `x` may be read-only, a `const` or
a temporary: `listener.on_event(e)`, `policy.delay(attempt)`. A method of the
same name comes first, so the field is then called as `(x.f)(args)`, and
`x.copy()` is always the copy. Calling a field of another type is E0103,
whose label says the field is not a function. <!--§9.1/field-calls-->

Two method names have a meaning of their own. `fn drop(mut self)` runs when a
value's owner ends, and `fn copy(self): T` is how a type with `drop` is copied
(section 10.7). A struct or an enum may declare them. <!--§9.1/special-methods-->

### 9.2 Enums and match

```uni
enum Direction { North, East, South, West }

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

const s = Shape.Circle(2.0)

match s {
    Circle(r) => print("circle of radius {r}")
    Rect(w, h) => {
        print("rectangle")
        print("{w} by {h}")
    }
}
```

- In expressions a variant is written `Type.Variant`, or by its name alone
  where a value of its type is expected (implicit members, below). Inside
  `match`, where the type is known, patterns use the bare variant name. <!--§9.2/variants-->
- An arm's body is an expression, a block, or one assignment, `return`,
  `break` or `continue`: `Some(n) => total += n`, `None => return 0`. In a
  `match` used as a value, an arm that leaves this way gives no value, so the
  other arms decide the type. <!--§9.2/arm-body-->
- `match` must cover every case. Patterns are literals (numbers, characters,
  strings, booleans), variants with bindings, tuples, `_`, and alternatives
  joined by `|`. <!--§9.2/patterns-->
- An arm may add a guard, `if condition`, after its patterns:
  `Some(n) if n > 10 => "big"`. The arm runs only when its patterns match and
  the guard is true; otherwise the next arms are tried. The guard sees the
  pattern's bindings and must be a `bool`. It may read them and change
  variables around the `match`, but it cannot move anything (E0140), because
  the next arms still match the same value. A guarded arm covers nothing for
  exhaustiveness, so `Some(n) if n > 0` still needs an arm for the other
  `Some` values. <!--§9.2/guards-->
- A binding written `mut name` changes the matched value in place; the
  scrutinee must be something that can be modified:
  `match self { Group(mut items) => items.push(x), _ => {} }`. <!--§9.2/mut-binding-->
- A box is matched by what it holds. A pattern other than a name or `_`,
  given a `Box<T>`, matches the `T` inside it, at any depth: with
  `left: Box<Tree<T>>`, `Node(v, Leaf, _)` matches a node whose left child is
  a leaf, and `match b { Leaf => 0, Node(_, _, _) => 1 }` matches a `Box<Tree>`.
  A name binds the box itself, as a view; on a temporary the arm may take it,
  or the parts of the value inside it (section 10.2). <!--§9.2/box-patterns-->
- An enum with no payloads is a C enum. An enum with payloads is a tag plus a
  union. <!--§9.2/layout-->
- Enums may be generic. Type arguments are inferred from the payloads or the
  expected type, or written out: <!--§9.2/generic-enums-->

```uni
enum Tree<T> {
    Leaf
    Node(value: T, left: Box<Tree<T>>, right: Box<Tree<T>>)
}

const t = Tree.Node(1, Box.new(Tree.Leaf), Box.new(Tree.Leaf))   // Tree<i64>
const empty = Tree<str>.Leaf
```

**Implicit members.** Where the expected type of an expression is a struct or
enum `T`, `T?` or `Result<T, E>`, a PascalCase name may be written without
its type when it names a member of `T` (or of `E`, for a `Result`): a variant,
or a constructor (below). <!--§9.2/implicit-members-->

```uni
enum Align { Start, Center, End }

fn place(text: str, align: Align = Start): String { ... }

place("title", align: Center)
const a: Align = End
if a == Center { }
wait(Seconds(5))            // `Duration.Seconds(5)`, a constructor
```

- The expected type comes from where the expression is: an argument, a field
  of a struct literal or variant, a `const` or `var` with a declared type, a
  `return`, an element of a list literal or children block, the other side of
  `==`, `!=` and the other comparisons, an arm of an `if` or `match` whose type
  is known, and a parameter's default. A generic type gives its type arguments:
  `Of(x)` where a `Holder<String>` is expected is `Holder<String>.Of(x)`. <!--§9.2/implicit-context-->
- The member is looked up before names in scope. Locals, functions and
  constants are never PascalCase, so it hides only type names, which are not
  values. Where an optional is expected, `Some` and `None` keep their meaning,
  and so do `Ok` and `Err` where a `Result` is. A program written without
  implicit members means what it meant. <!--§9.2/implicit-lookup-->
- A name that is a member of both `T` and `E` where a `Result<T, E>` is
  expected is E0148, with a suggestion that writes each type. A PascalCase
  name that is no member of a struct or enum expected there is E0103, which
  names the type and its closest member. Where no type is expected, a bare
  variant or constructor is E0110, with a suggestion that writes its type. <!--§9.2/implicit-errors-->
- A chain of method calls that starts with a call of an implicit member,
  `Text("a").tooltip("b")`, looks the member up in the type the chain is
  expected to give, and each call in it must give that type (E0101). <!--§9.2/implicit-chains-->
- **Constructors.** A static function declared in a type whose result is that
  type, with its own type arguments, is a *constructor*:
  `fn Seconds(n: i64): Duration`. It may be named in PascalCase, as a variant
  is, and is called like one: `Duration.Seconds(5)`, or `Seconds(5)` where a
  `Duration` is expected. A PascalCase static function that does not return
  its own type is E0003, with a fix that renames it, and a variant and a
  function of one enum may not share a name (E0112). <!--§9.2/constructors-->

### 9.3 Optionals

`T?` holds `Some(value)` or `None`. There is no null in safe code. <!--§9.3/optionals-->

| Operation | Meaning <!--§9.3/operations--> |
|---|---|
| `opt ?? fallback` | The value, or `fallback` when `None` |
| `if const x = opt { }` | Run the block with `x` bound when there is a value |
| `match opt { Some(x) => ..., None => ... }` | Handle both cases |
| `opt?.field`, `opt?.method(args)` | Optional chaining: `None` when `opt` is `None`, otherwise the rest of the chain applied to the value |
| `opt?` | In a function returning an optional: return `None` early |
| `opt!` | Assert there is a value (checked in debug builds only) |
| `opt == None`, `opt != None` | Whether it is empty; works for any optional |
| `result.ok()`, `result.err()` | One side of a `Result` as an optional (a copy) |

The right side of `??` may also leave instead of giving a value: `return`,
`break`, `continue`, or an expression that never finishes, such as `panic(...)`. <!--§9.3/coalesce-leaves-->

```uni
const first = items.first() ?? return 0
const n = i64.parse(text).ok() ?? continue
```

**Optional chaining.** In `user?.address?.city.to_upper()`, the first `?`
whose value is `None` makes the whole chain `None`; otherwise the chain goes
on. The result is an optional, never an optional of an optional, and a value
that lives inside the optional (such as a `String` field) is copied out.
Followed by `.` on a `Result`, `?` keeps its usual meaning and returns the
error early: `fs.read_text(path)?.lines()`. To return early on an optional
instead, write `const x = opt?` and continue from `x`. <!--§9.3/chaining-->

An optional pointer-like type (`Box<T>?`, `shared T?`) is a single nullable
pointer, with no extra tag. <!--§9.3/nullable-->

### 9.4 Errors

```uni
fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?          // on failure, return the error to the caller
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16                     // a plain value becomes Ok(value)
}
```

- `Result<T>` is `Result<T, Error>`. `Error` is a built-in struct with a
  `message: String` field; `error("...")` creates one. <!--§9.4/result-->
- `Result<T, E>` uses your own error type, typically a plain enum, and then
  costs no more than a C error code. <!--§9.4/custom-error-->
- `value?` unwraps `Ok` or returns the error from the enclosing function,
  converting it when the function's error type is different (below). <!--§9.4/try-->
- `match`, `??`, `.is_ok()` and `.is_error()` also work on results. The
  patterns are `Ok(value)` and `Err(e)`; with an enum error type,
  `Err(MissingKey)` matches one variant. <!--§9.4/handling-->
- `Ok(value)` and `Err(e)` may always be written out, and must be when `T`
  and `E` are the same type. <!--§9.4/ok-err-->
- A `Result` cannot be silently dropped. Write `_ = f()` to discard one. <!--§9.4/discard-->
- `main` may return `Result<void>`. If it returns an error, the program prints
  `error: <message>` to standard error and exits with status 1. <!--§9.4/main-result-->

**Converting errors with `?`.** When the error of `value?` has another type
than the function's, `?` converts it, and only then: <!--§9.4/converting-->

- To the built-in `Error`, when the error's type implements `Display`. The
  message is its `display()`. So a function returning `Result<T>` can use `?`
  on a `Result<T, ParseError>`, and so can `main` and `test` blocks. <!--§9.4/convert-display-->
- To any other type `E`, through a static function of `E` named `from` that
  takes the error's type and returns `E`. It may take the error with `own`. <!--§9.4/convert-from-->

```uni
enum AppError implements Display {
    Parse(error: ParseError)
    Io(message: String)

    fn from(own e: ParseError): AppError { return AppError.Parse(e) }
    fn from(own e: Error): AppError { return AppError.Io(e.message) }

    fn display(self): String {
        return match self {
            Parse(e) => "bad config: {e}",
            Io(m) => m.copy(),
        }
    }
}

fn load(path: str): Result<Config, AppError> {
    const text = fs.read_text(path)?        // an `Error`, through the second `from`
    return parse_config(text)?              // a `ParseError`, through the first
}
```

- A type may have several `from` functions, each taking one value of a
  different type; `from` is the only name a type may declare more than once.
  `AppError.from(e)` calls the one that takes `e`'s type; when none does, or
  a value such as a literal fits several, it is E0145. Two `from` functions
  that take the same type are E0112. <!--§9.4/several-from-->
- There is one step at most: an error is not converted to `Error` and then on
  to another type. A `from` declared in another file must be `pub`
  (section 12). Errors whose type is a type parameter are not converted. <!--§9.4/convert-once-->
- With no way to convert, `?` is E0121, and the message names what to add:
  `implements Display` with a `display` method, or a `from` function. <!--§9.4/no-conversion-->
- The conversion runs only when there is an error, in async functions too;
  it costs one call. <!--§9.4/conversion-cost-->

## 10. Memory [core]

Memory is freed automatically, with no garbage collector. There are four ways
to hold data, and each states its cost. <!--§10/kinds-->

| Kind | Examples | Freed | Cost compared with C <!--§10/kinds-table--> |
|---|---|---|---|
| Plain values | numbers, plain structs, fixed arrays | Never allocated | None |
| Owned | `String`, `List<T>`, `Map<K, V>`, `Box<T>`, types with `drop`, structs containing them | When the single owner goes out of scope | None; a type's `drop` runs first |
| Shared | `shared T`, `shared mut T` | When the last handle goes away | One counter per object, updated when a handle is copied or dropped |
| Manual | `*T`, `Arena`, inside `unsafe` | By your code | None |

### 10.1 Owners

Every owned value has exactly one owner: a variable, a field, or a collection
slot. When the owner goes out of scope the value is freed, in reverse order of
declaration. A type that holds something outside memory, such as a socket,
declares `drop` to release it then (section 10.7). <!--§10.1/owners-->

### 10.2 Moves

Assigning an owned value to another variable, passing it to an `own`
parameter, or returning it **moves** it. The original variable cannot be used
afterwards; doing so is a compile error. Nothing is copied. <!--§10.2/moves-->

```uni
const a = build_squares(1000)
const b = a                 // moved: `a` is no longer usable
const c = b.copy()          // an explicit, independent copy
```

- `.copy()` exists on every type but those with `drop` and no `copy` of their
  own, and those holding one (E0311), and makes a deep copy, of the same type: on a
  `Box<T>` it gives a new `Box<T>` holding a copy of the value. Where a `T` is
  wanted (a variable given the type, an argument), the copy of a box is of the
  value alone: `const p: Point = b.copy()`, `consume(b.copy())`. <!--§10.2/copy-->
- Assigning a new value to a moved `var` makes it usable again. <!--§10.2/reassign-->
- A field may be moved out of a local variable; the variable as a whole is then
  unusable and its remaining fields are freed at scope end. Not out of a value
  whose type has `drop`, which needs the whole value (E0310). <!--§10.2/field-move-->
- A value cannot be moved out of a collection by indexing. Use `pop`, `remove`
  or `swap`. <!--§10.2/no-index-move-->
- A value can be taken out of a temporary, which nothing else can reach.
  `opt!` on a temporary optional gives the value itself, as in
  `store.add(parse(text).ok()!)`. A `match` on a temporary lets its arms take
  the parts they bind, as in `Err(e) => Err(e)`; whatever an arm leaves is
  freed when the `match` ends. Parts inside a value whose type has `drop` stay
  where they are (E0310). A temporary box is taken the same way:
  `match parse(text) { Node(v, left, _) => keep(left) }` with
  `parse(text): Box<Tree>` moves `left` out of the tree in the box, and the box
  and the rest of the tree are freed when the `match` ends. <!--§10.2/temporaries-->
- `b.*` moves the value out of a box it owns, as a field is moved out of a
  local variable: `consume(b.*)` leaves `b` moved, and the box itself is
  freed at the end of its scope. <!--§10.2/box-move-out-->

### 10.3 Views

A **view** refers to data owned elsewhere. Views are created by: <!--§10.3/views-->

- passing an argument to a parameter that is not `own`; <!--§10.3/view-param-->
- reading an owned value from inside something, as in `const title = track.title`
  or `const first = names[0]`; <!--§10.3/view-read-->
- slicing, as in `items[1..4]` or `text[0..5]`; <!--§10.3/view-slice-->
- iterating, as in `for line in text.lines()`; <!--§10.3/view-iterate-->
- calling a function whose return type is a view. <!--§10.3/view-call-->

A type is **view-bound** if it is a view (`str`, `[T]`, `&T`) or has a view
among its type arguments or elements, such as `List<str>`, `(str, i64)` or
`str?`. <!--§10.3/view-bound-->

The rules: <!--§10.3/rules-->

1. **Views are short-lived.** A view-bound value can be a local, a parameter
   or a return value. It cannot be a field of a struct or enum you declare,
   the contents of a `shared` value, or captured by an owned closure. To keep
   the data, call `.copy()` to get an owner. (A top-level constant may hold
   views of literals, such as a `[str; 3]`, which point at static data.) An
   owned closure that reads only plain fields of a view keeps copies of those
   instead (section 8.2). <!--§10.3/short-lived-->
2. **The owner is frozen while a view is in use.** From the creation of a view
   to its last use, the data it points into cannot be modified, moved or freed.
   Using a view after its owner changed is E0308. The details are below. <!--§10.3/frozen-->
3. **Returned views come from parameters.** A function may return a view only
   if it is derived from its parameters or from static data, not from a local
   or a temporary (E0304), even through a view variable pointed at one. An empty
   `[]` owns nothing and may be returned as a `[T]`. The return type
   is written `str`, `[T]`, or `&T` for a view of a single value. The caller
   treats the result as viewing every argument it passed by view. <!--§10.3/returned-views-->
4. **Mutable views are named with `mut`.** `mut first = lists[0]` names a
   place, and changes made through `first` go to it. While it is in use, its
   owner is reached only through it (below). A view declared with `const` or
   `var` changes nothing (E0206), and `var n = counts.get_or_insert(word, 0)`
   would copy a plain value out of the map, so that changes to `n` were lost
   (E0211); both errors suggest `mut`. A mutable view cannot be returned,
   stored or captured by an owned closure: those need an owner, made with
   `.copy()`. <!--§10.3/mut-views-->

`&` appears only in return types. Parameters are already views, and locals
infer it. <!--§10.3/ref-return-->

```uni
fn longest(tracks: [Track]): &Track { ... }

const top = longest(playlist)       // `playlist` is frozen while `top` is used
print(top.title)
playlist.push(new_track)            // fine: `top` is not used after this point
```

**What freezing means.** The check follows the function's control flow, so a
view is only in the way where it can still be used: <!--§10.3/flow-->

```uni
var names: List<String> = ["ana", "ben"]
const first = names[0]              // a view into `names`
print(first)
names.push("cat")                   // fine: `first` is not used again
print(first)                        // E0308 if this line is added
```

- **A change** is an assignment, a call that takes the value as `mut` (a
  `mut self` method such as `push` included), a move, or a borrowed closure
  that does one of these. <!--§10.3/change-->
- **Pointing a view variable elsewhere is not a change.** A `str` or slice
  variable is itself a view, so after `rest = rest[1..rest.len]` the views
  taken from `rest` before still point into the data it pointed into. <!--§10.3/repoint-->
- **Fields are separate.** A view of `user.name` is not disturbed by
  `user.visits += 1`. Elements of a list or map are not told apart: a view of
  `items[0]` ends when any part of `items` changes. <!--§10.3/fields-separate-->
- **A call does not change what its other arguments point into** (E0208):
  `text.push(text[0..2])` and `clear(mut names, names[0])` are refused, and so
  is a closure that uses the value its call changes, as in
  `items.sort_by((a, b) => a + items.len < b)`, or that changes what another
  argument points into, as in `each(() => items[0].push(1), items)` and
  `apply(() => names.clear(), names[0])`. Arguments that are copied (numbers,
  plain structs) are free: `items.push(items.len)`. A function value is given
  its arguments as a function is. <!--§10.3/call-arguments-->
- **A place inside a `shared mut` object given as `mut`** (`mut bag.items`, or
  `bag.update()` for a `mut self` method) cannot be given together with another
  argument that is, or holds, a `shared mut` or `weak mut` handle to an object
  of the same type (E0208): it may be the same object, through which the call
  could view the place while changing it. A value given to `own` is not looked
  into, and a closure argument is checked as it runs (section 15). <!--§10.3/call-arguments-handles-->
- **Operands are worked out in order, like arguments** (E0208): a later operand
  of an operator, or a later part of a tuple or list, may not change what an
  earlier one points into, as in `names[0] == take(mut names)`. <!--§10.3/operands-->
- **A `for` loop freezes what it goes through** (E0309): the list, map, set or
  text cannot grow, shrink or be replaced inside the loop. Changing an element
  in place is allowed (`items[i].count += 1`, `for mut item in items`), and so
  is a change followed by `break` or `return`. <!--§10.3/for-freezes-->
- **A change through a mutable view** (a `mut` name, a `for mut` element, a
  `mut` pattern binding) ends the other views of the same data, but not the
  views it was made from. <!--§10.3/mut-change-->
- **A deferred expression** uses its views when its block exits, so they must
  still be good then: `const first = names[0]`, `defer print(first)`, then
  `names.clear()` is E0308. <!--§10.3/defer-views-->
- **A view cannot outlive what it points into** (E0318). A local is freed at
  the end of its block, and a temporary, a value made for one statement such
  as the result of a call that is not kept, at the end of its statement. A
  declaration keeps the temporaries of its value to the end of its block, and
  a `for` loop or `match` over one keeps it until the loop or `match` ends. So
  `best = up` inside a loop that declares `up`, then `print(best)` after it, is
  refused, and so are `v = id(make())` then `print(v)`, a block or `match`
  whose value is a view of a local or temporary of its own, a borrowed closure
  pointing a variable of the enclosing function at one of its locals, or at
  what one of its parameters points into (a parameter is lent to the closure
  for the call, by a caller the enclosing function does not see: `each(names,
  (s) => { last = s })` is refused, and `last = s.copy()` is not), and a
  deferred expression using a view of a local declared after the `defer`. <!--§10.3/outlives-owner-->
- **A stored view is still a view.** Storing a view into a view-bound value,
  as in `names.push(word)`, `names[0] = word`, `counts[word] = 1` for a
  `Map<str, i64>` or `pair.0 = word`, makes that value view what `word` points
  into, so the owner is frozen, and must live, while the value is used. A
  function given a view-bound value as `mut` may store its other arguments in
  it: after `add(mut names, word)`, `names` views what `word` does. A `mut`
  parameter outlives the call, so a view of the function's own locals or
  temporaries cannot be stored in it (E0318). <!--§10.3/stored-views-->
- **A type parameter given a view type holds a view.** `wrap<str>(word)` views
  what `word` points into, through an `own` parameter as well. A generic
  struct or enum cannot be given a view type (E0302), as rule 1 says. <!--§10.3/generic-views-->
- A function returning a view is taken to view every argument it got by view,
  so `const top = longest(names)` freezes `names` while `top` is used. It
  cannot return a view reached through a `shared mut` handle (E0317), as in
  `return self.bag.items[0]` with `bag` a `shared mut Bag`: another handle
  could change that object while the caller uses the view. It returns a copy,
  or the handle, through which the caller's view is checked (section 15). <!--§10.3/view-returning-call-->

To keep data across a change, copy it: `const first = names[0].copy()`. <!--§10.3/copy-to-keep-->

**Mutable views.** `mut name = place` names a place in data owned elsewhere so
that it can be changed in place. The place is a variable, a field, an element
(`items[i]`, `grid[r][c]`), the value of an optional (`maybe!`),
the value of a map entry (`map.get_or_insert(key, start)`), or any of these
inside a `shared mut` object; the owner must be one that may change (a `var`,
a `mut` parameter, `mut self`). A new value, a view such as `str` or a slice
element, and a locked value cannot be named this way (E0213, E0713). <!--§10.3/mutable-views-->

```uni
var groups = Map<String, Group>.new()
for row in rows {
    mut g = groups.get_or_insert(row.key, Group {})
    g.count += 1                    // changes the entry in the map
    g.total += row.value
}

mut first = lists[0]
first.push(4)                       // changes lists[0]
first = [7]                         // replaces lists[0]; the old list is freed
print(lists)                        // fine: `first` is not used again
```

- **The owner is reached only through it.** From the declaration to its last
  use, the data the view points into cannot be read, changed, moved or viewed
  again except through the view (E0212). `print(lists.len)` between
  `mut first = lists[0]` and `first.push(4)` is refused, and so is a second
  `mut b = lists[1]` while `first` is in use. Fields are separate, as for other
  views: `mut name = user.name` leaves `user.visits` free. <!--§10.3/mut-exclusive-->
- A `for mut` element and a `mut` pattern binding are mutable views too, and
  follow the same rule: `for mut x in items { x += items[0] }` is E0212. <!--§10.3/mut-loop-pattern-->
- **Assigning to it changes the place.** A `mut` name is never pointed
  somewhere else. <!--§10.3/mut-assign-->
- **It does not escape.** It is a view: returning it, storing it in a field,
  moving it into an `own` parameter or capturing it in an owned closure needs
  `.copy()` (E0303, E0307). A closure passed to a call may change the place
  through it. <!--§10.3/mut-no-escape-->
- **Across `await`.** While a task waits, other tasks run, and they may change
  a `shared mut` object through their own handles. A mutable view into one
  cannot be used after an `await` (E0214); name the place again. A view into a
  local's data may cross an `await`: no other task can reach it. <!--§10.3/mut-await-->
- **`shared mut`.** Through one handle the rules above apply. A change made
  through another handle while the view is in use stops the program where
  the view is next used, and so does a view made through another handle of a
  place a call is changing through a `mut` parameter (section 15). <!--§10.3/mut-shared-->
- In C it is a pointer to the place, so it costs nothing. <!--§10.3/mut-cost-->

### 10.4 Why this is enough

These rules are checked inside one function at a time, with no annotations.
They guarantee that safe code never reads freed memory, and they give the
compiler the no-overlap facts C compilers need for their best optimisations. <!--§10.4/guarantee-->

### 10.5 Shared data

```uni
const grass = shared Texture { name: "grass", width: 16, height: 16 }
const a = Sprite { texture: grass, x: 0.0, y: 0.0 }     // copies the handle
const b = Sprite { texture: grass, x: 16.0, y: 0.0 }
```

- `shared value` moves a value into a reference-counted allocation.
  Copying a handle adds one to the count; dropping one subtracts one; the value
  is freed at zero. Passing a handle to an ordinary parameter does not touch
  the count. <!--§10.5/shared-->
- `shared` needs a value: `shared f()` where `f` returns nothing is an error
  (E0101). <!--§10.5/shared-needs-value-->
- Unlike other owned values, a handle stays usable after it is assigned,
  stored in a field or passed to an `own` parameter: the handle is copied.
  When the handle is not used again afterwards it is moved instead, and the
  count does not change. <!--§10.5/handle-copied-->
- `shared T` is immutable for its whole life. <!--§10.5/immutable-->
- `shared mut T` may be modified through any handle: `counter.hits += 1`.
  Modifying an object while a view into it is active elsewhere is a bug, which
  stops the program in every build (section 15). <!--§10.5/shared-mut-->
- `weak handle` creates a handle that does not keep the object alive.
  `w.get()` returns an optional strong handle. Use `weak` for back-references
  such as a child pointing at its parent; a cycle of strong handles is never
  freed. <!--§10.5/weak-->
- Copying a value that holds handles (`point.copy()`, a struct passed to an
  async function) copies the handles, so the copy shares their objects.
  `handle.copy()` itself makes a new object with a copy of the value. <!--§10.5/copy-handles-->
- A function value behind a handle is called directly: `const h = shared f`,
  then `h(x)`. <!--§10.5/fn-handle-->
- `ref_count(handle)` and `same(a, b)` report the count and whether two
  handles point at one object. <!--§10.5/ref-count-->

### 10.6 Manual memory

See section 14. <!--info-->

### 10.7 Cleanup: `drop`

A struct or enum that stands for something outside memory, such as a socket,
a C library's handle, a child process or a place in a pool, says how to release
it with a method `drop`: <!--§10.7/drop-->

```uni
// One of a limited number of places, given back when the permit ends.
struct Permit {
    free: Mutex<i64>

    // Gives the place back now. It takes the permit, so it cannot be used again.
    fn release(own self) {}

    fn drop(mut self) {
        self.free.lock() += 1
    }
}

fn take(free: Mutex<i64>): Result<Permit> {
    if free.lock() == 0 {
        return error("no place left")
    }
    free.lock() -= 1
    return Permit { free: free }
}

fn work(free: Mutex<i64>, fail: bool): Result<void> {
    const p = take(free)?
    if fail {
        return error("failed")      // `drop` runs here: the place goes back
    }
    p.release()                     // or here, at the end of `release`
}
```

- **The method.** `fn drop(mut self)`: it gets the whole value, takes nothing
  else and returns nothing (E0141). It cannot be `async`, `@blocking` or fail,
  since it may run in async code and nothing waits for it or sees its result;
  work that may wait or fail goes in a method callers call first, such as
  `close`. <!--§10.7/method-->
- **When it runs.** Exactly once, when the value's owner ends: at the end of
  its scope, on `return`, `?` and `break`, when it is replaced by an
  assignment, when it is removed from a list or map or the collection is
  dropped, when the last `shared` handle to it goes, at the end of the
  statement for a temporary, and when a task that holds it is cancelled.
  `drop` runs while the value is whole, and its fields are dropped after it.
  An assignment puts the new value in its place before the old value's
  `drop` runs, so a `drop` that changes that place (through a `shared mut`
  handle) changes the new value. A value that was moved is dropped by its new
  owner only. A panic or `os.exit` ends the program without running it, and a
  panic that fails only a request leaves undropped what the function that
  panicked and the calls it was in hold (section 7). <!--§10.7/when-->
- **Owned, never plain.** A type with `drop`, and any type that holds one in a
  field, a variant, a list, map, optional or `Box`, is owned: assigning it,
  passing it to `own` or returning it moves it. It is never copied: not by
  `.copy()` (E0311), not by an async function that keeps a copy of a
  read-only argument (E0705, write `own`), and not by boxing it as `any I`,
  whose box can be copied. A type whose values can be duplicated says how
  with `fn copy(self): T`, which then makes every copy. To use one value from
  several places or tasks, put it behind `shared`: the handles are copied,
  and `drop` runs with the last one. <!--§10.7/owned-->
- **Whole values only.** Moving a field out of such a value, or a part a
  `match` binds inside it, is E0310: `drop` needs all of it. Copy the part,
  or move the whole value. <!--§10.7/whole-->
- **Closing early.** The pattern is that `drop` does the cleanup, and a method
  that ends the value early takes `own self`: `fn close(own self)` does what
  must happen first (sending a goodbye, reporting an error) and leaves the
  release to `drop`, which runs as `self` goes out of scope at the end of
  `close`. No flag is needed to stop a second release. Since the value moved
  into `close`, using it afterwards is a compile error (E0301), as is closing
  it twice: a use after close cannot happen. `defer conn.close()` moves
  `conn` when the block ends. <!--§10.7/close-early-->
- **What `drop` may do.** It runs wherever the value happens to end, so it
  must not wait: no `await`, no blocking network I/O. Release what is held
  (close a descriptor, free a C handle, give back a pool slot) and leave
  polite goodbyes to `close`. <!--§10.7/no-wait-->
- In C, a value of a type with `drop` carries a `bool` set by its literal and
  cleared when it is moved (a move zeroes the source) or dropped; the
  generated drop function runs `drop` only for a value whose flag is set.
  Types without `drop` get no new code. <!--§10.7/c-flag-->

## 11. Generics and interfaces [core]

```uni
interface Shape {
    fn area(self): f64
    fn name(self): str
}

struct Circle implements Shape {
    radius: f64

    fn area(self): f64 { return math.PI * self.radius * self.radius }
    fn name(self): str { return "circle" }
}

fn describe<T: Shape>(shape: T): String {       // one compiled copy per type: no runtime cost
    return "{shape.name()} with area {shape.area():.2}"
}

fn total_area(shapes: [Box<any Shape>]): f64 {  // one copy; each call goes through a method table
    var total = 0.0
    for shape in shapes {
        total += shape.area()
    }
    return total
}

struct Stack<T> {
    items: List<T>

    fn push(mut self, own item: T) { self.items.push(item) }
    fn pop(mut self): T? { return self.items.pop() }
}
```

- Generic functions and types are compiled separately for each set of type
  arguments, as if written by hand for that type. <!--§11/monomorphized-->
- `<T: A + B>` requires `T` to implement interfaces `A` and `B`. <!--§11/bounds-->
- A type lists the interfaces it implements after `implements` and defines
  their methods in its body. <!--§11/implements-->
- `any Interface` is the only form of dynamic dispatch and is always written
  out. `b.copy()` on a `Box<any I>` gives a new `Box<any I>`, copying the value
  inside through its method table. <!--§11/any-->
- An interface method may be `async fn`, implemented by an `async fn`: called
  through the interface it gives a `Task`, and its read-only arguments are
  copied for the task as for any async function (section 21). A method marked
  `@blocking` in the interface may be implemented by one that blocks; a
  `@blocking` implementation of a method the interface does not mark is E0132,
  since a call through the interface must know it may wait. Parameters may
  have defaults and be passed by name, as for functions. <!--§11/async-blocking-methods-->

```uni
interface Store {
    async fn load(self, key: str): Result<String>
    @blocking
    fn load_blocking(self, key: str): Result<String>
}
```
- Interface methods have no type parameters of their own: a call through a
  method table cannot be compiled once for each type argument. A generic method
  implements one when its type parameters can be chosen to match it:
  `fn transaction<T>(self, own body: fn(Tx): Task<Result<T>>): Result<T>`
  implements `fn transaction(self, own body: fn(Tx): Task<Result<void>>): Result<void>`
  with `T` as `void`. Calls through the interface use that copy; direct calls
  may use any `T`. <!--§11/no-generic-methods-->
- Built-in interfaces: `Eq`, `Ord`, `Hash` and `Display`. `Eq`, `Ord` and
  `Hash` are provided automatically for types whose parts have them (section
  6 says how values compare), and `Display` replaces how a value prints
  (section 13). <!--§11/builtin-interfaces-->
- **[later]** `Iterator<T>`, so that a type of your own can be looped over
  and chained like the built-in iterators of section 13, and generic
  interfaces (`interface Source<T>`). Both are designed but not built: the
  compiler refuses them with E0900. <!--§11/iterator-later-->
- A `Box<any I>` can be copied, which copies the value inside into a new box, so
  a value that holds a closure or a task cannot be boxed as `any I` (E0138),
  nor one whose type has `drop` and no `copy` (E0311). <!--§11/box-any-copy-->
- An interface method takes `self`, `mut self` or `own self`. Called through a
  `Box<any I>`, an `own self` method takes the box: the value leaves it, and
  the method owns it, as `sql.Database`'s `close(own self)` does. <!--§11/receivers-->

**What generic code does with a type argument.** A type parameter may stand for
any type, but the type argument must suit what the generic code does with
values of it. The compiler works this out from the body of each generic
function, following its calls to other generic functions, and checks every
call, function value and closure that gives type arguments: <!--§11/type-arguments-->

- Code that **keeps** values of `T` after the call that made them cannot be
  given a view-bound type for `T` (E0315): `str`, `[T]`, `List<str>`, or a
  struct holding one. A value is kept when it is an argument or the result of
  an async function, what an async closure uses (each task keeps a copy),
  what an owned closure captures, or the contents of a `shared` value. So
  `later<str>(text)` is refused when `later` is async; `later<String>` is not. <!--§11/keeps-->
- Code that **copies** values of `T` cannot be given a type that cannot be
  copied (E0316): a closure, a task, or a type holding one, and a `shared`
  handle to one, since `x.copy()` on a handle copies the object. Values are
  copied by `.copy()`, by the copies a task keeps (an async function's
  read-only slice arguments, what an async closure uses), by `List.filled`
  and `extend`, and by boxing as `any I`. `fn dup<T>(x: T): T { return x.copy() }`
  cannot be given a closure; a list of `shared` handles to closures can be
  copied, and the copies share the closures. <!--§11/copies-->

The error points at the call that gives the type argument, and at the place in
the generic code that keeps or copies the value. <!--§11/error-places-->

### 11.1 Component types

The standard library's experimental `ui` module (section 22,
[docs/proposals/ui.md](docs/proposals/ui.md)) declares the interface
`Component`, which the compiler knows as it knows `Display`. A struct that
implements `ui.Component` is a **component type**, and the rules below are
experimental with the module. <!--§11.1/component-->

```uni
struct SearchBox implements ui.Component {
    placeholder: String = "Search"          // a prop, from the parent
    on_search: ui.Event<String>             // an event, up to the parent
    @state query: String = ""               // its own, kept between builds

    fn view(self): ui.View<SearchBox> {
        return Row(gap: 8) {
            TextField(self.query, placeholder: self.placeholder,
                on_change: (mut me, text) => me.query = text,
                on_submit: (me) => me.on_search(me.query))
        }
    }
}

// in any component's view:
SearchBox(placeholder: "Find a book", on_search: Library.show_results)
```

- Its `view` must be `fn view(self): ui.View<C>`, with `C` the struct itself:
  a missing or different `view` is E0137. A component type cannot be generic
  yet (E0900). <!--§11.1/view-->
- `@state` before a field makes it the component's own state; its other
  fields are its **props**. `@state` on a field of a struct that is not a
  component type is E0006. <!--§11.1/state-->
- When its parent's view is built again and gives a component props equal to
  the ones it has (each compared with `==`, events left out), and no handler
  of the component or of one inside it ran, the component keeps the view it
  built last: its `view` is not called. A prop that is a function is equal to
  the same function, or the same closure when it uses no variable from around
  it. Any other prop that cannot be compared, or that holds a `shared` handle
  or children, is never equal. `@memo(false)`
  before a component type makes it build whenever its parent does; `@memo`
  takes only `false` (E0006). <!--§11.1/memo-->
- Where a `ui.View<P>` is expected, a component type may be called like a
  function, which places the component in the view. The call is to a
  constructor derived from the struct's fields: one parameter for each, of the
  same name, in declaration order, given by position or by name, and `key:
  i64? = None` after them, as every element takes. <!--§11.1/call-->
- A `String` field is a parameter of type `str`, and a `List<T>` field of a
  type that can be copied one of type `[T]`; the component keeps a copy, as
  `Text` keeps its text. Any other field is taken as it is: plain values are
  copied, `shared` handles copied as handles, other owned values moved. <!--§11.1/call-props-->
- A field of type `ui.Event<T>`, which is `fn(T)`, is a parameter of type
  `fn(mut P, own T)`, and one of type `ui.Event<void>` a parameter of type
  `fn(mut P)`: a handler of the parent's. The field holds a function that,
  when the component calls it (`me.on_search(me.query)`), queues the
  parent's handler with a copy of the value; queued handlers run right after
  the component's own handler, innermost component first, in the order they
  were queued. <!--§11.1/call-events-->
- A field `children: ui.Children` takes the block after the call, a children
  block of `ui.View<P>` elements (section 8.2), which the component places with
  `Slot(self.children)`. A block after the call of a component without one is
  E0101. <!--§11.1/call-children-->
- A field with a default is a parameter with that default, an event field with
  no default one whose default is an event no one hears, and a `children` field
  one with no children. The argument of an `@state` field is used only the
  first time the component appears at its place in the view. A field with no
  default must be given (E0102). <!--§11.1/call-defaults-->
- The arguments are worked out in the order they are written, as a struct
  literal's fields are (section 6). <!--§11.1/call-order-->
- A component call anywhere a view is not expected is E0408: the component's
  value itself, as `ui.run` takes it, is written as a struct literal. In a
  struct literal of a component type, an event field with no default and a
  `children` field may be left out, as in a call. <!--§11.1/call-elsewhere-->
- Given where one of the component's handlers is expected (`fn(mut C)`, or
  `fn(mut C, own T)` for an event with a value), `self.on_x`, an event of the
  component, forwards it: it stands for `(me) => me.on_x()` (or `(me, value)
  => me.on_x(value)`), which calls the event of the component the handler is
  given. <!--§11.1/forward-->
- A component placed by a component call somewhere in the program cannot
  change its props through a `mut` parameter, in a handler or a `mut self`
  method (E0409): its parent gives them again each time its view is built. A
  component that is only ever the root of a program or a test has no parent,
  and all its fields are its state. <!--§11.1/props-->
- The compiler writes three methods for each component type, which the
  framework calls: `ui_instance`, `ui_props` and `ui_listen`. They are not
  written by hand. <!--§11.1/written-methods-->

## 12. Modules [core]

```uni
// main.uni
import math                         // standard library: math.sqrt(x)
import shapes.circle                // shapes/circle.uni: circle.area(c), circle.Circle
import shapes.square as sq          // renamed: sq.area(s)
import util.text.{slugify, Style}   // names brought in directly: slugify(title)
import c "sqlite3.h"                // a C header (section 14)

// shapes/circle.uni
pub struct Circle {                 // `pub`: other files may use it
    pub radius: f64                 // other files may read and set it
    label: String = "circle"        // private to this file
}
pub fn area(c: Circle): f64 { return PI_ISH * c.radius * c.radius }
const PI_ISH = 3.14                 // private to this file
```

- One file is one module. Folders group files; there are no folder modules
  and no index files. <!--§12/files-->
- `import a.b` loads the file `a/b.uni` from the **project root**, whatever
  file the import is written in, so every file names a module the same way.
  The root is the nearest folder above the entry file that holds a
  `uni.toml` (which the package manager will also read), or else the entry
  file's own folder. A missing file is E0501. <!--§12/root-->
- `import a.b` binds the last part of the path, `b`, as the module's name in
  this file; `as` renames it. `import a.b.{x, y as z}` instead brings the
  named items in directly. A module's items are reached as `b.item`:
  `b.f(...)`, `b.CONST`, `b.Type { ... }`, `b.Type.function()`,
  `b.Enum.Variant`, and in types `b.Type` and `b.Generic<T>`; interfaces as
  `implements b.Shape`, `T: b.Shape` and `any b.Shape`. <!--§12/binding-->
- A module's name is only ever written before a dot, so a function may share
  it: with `import json`, a file may declare `fn json(...)`, and
  `json.parse(text)` is still the module. Other declarations may not share a
  module's name (E0112). <!--§12/module-name-->
- `import a.b.Name` for a name inside `a/b.uni` is E0501, with a fix that
  writes `import a.b.{Name}`. <!--§12/import-name-->
- Items are private to their file unless marked `pub` (functions, structs,
  enums, constants and interfaces). Using a private item from another file is
  E0506, with a fix that adds `pub`; an item the module does not have is
  E0505. <!--§12/pub-->
- The fields, methods and static functions of a struct or enum are private to
  its file in the same way, unless marked `pub`: `pub radius: f64`,
  `pub fn area(self): f64`. A `pub` member can be used wherever its type can.
  Using a private one from another file is E0508. The fix that adds `pub`,
  here and for E0506, is offered only for the project's own files, never for
  the standard library or a dependency. <!--§12/member-pub-->
- Enum variants and their values are always public with the enum, so other
  files can make them and match on them. <!--§12/variants-public-->
- A method that implements an interface or `Display` is public whether or not
  it says `pub`: any code can call it through the interface anyway. <!--§12/interface-methods-public-->
- A struct literal in another file may give only `pub` fields, and the private
  ones take their defaults. So a module can keep its own state beside the
  fields its users set (`http.Client { timeout_ms: 5000 }` leaves the
  connection pool alone). A type with a private field that has no default can
  only be made in its own file, usually by a `pub` function. Requiring every
  field to be public instead would forbid that pattern, and requiring none
  would let other files skip invariants the module keeps. <!--§12/private-literal-->
- Privacy is about names only: printing a value, `==`, ordering and hashing
  use every field, private ones too. <!--§12/privacy-names-->
- `export` is another spelling of `pub`, for those who know it from
  JavaScript: `export fn area(...)` and `pub fn area(...)` mean the same, a
  file may use both, and `uni fmt` leaves each as written. <!--§12/export-->
- Imports may form cycles: the whole program is checked and generated at once,
  so the order of files never matters. <!--§12/cycles-->
- The program's `main` and `test` blocks are those of the file given to
  `uni run`, `uni build` or `uni test`. Other files may have their own `main`
  and tests, which run when that file is the one given. `uni run folder` runs
  `folder/main.uni`. <!--§12/entry-->
- Names from different files never clash: each file's items are kept apart in
  the generated C. <!--§12/no-clash-->
- The prelude is always available, with no import: `print`, `eprint`,
  `error`, `panic`, `Some`, `None`, `Ok`, `Err`, `String`, `List`, `Map`,
  `Set`, `Box`, `Result`, `Error`, `Task`, `Mutex`, `Channel`, `spawn`,
  `ref_count`, `same`, `size_of`, and for `unsafe` code `alloc`, `free` and
  `Arena`. These names, and those of the built-in types, cannot be declared
  again (E0112). <!--§12/prelude-->
- A program starts at `fn main()` or `fn main(): Result<void>`, or their
  `async` forms (section 21). <!--§12/main-->
- Command-line arguments come from the `os` module: `os.args()` returns a
  `[str]` whose first element is the program name. <!--§12/args-->
- The standard library modules written in C are `math`, `os`, `time` (section
  21), `io`, `fs` and `process` (section 13); the rest are written in Uni
  (section 13). <!--§12/std-modules-->

### 12.1 Packages

A package is a folder with a `uni.toml`, kept in a git repository; its
versions are the repository's tags (`v1.2.0` or `1.2.0`). <!--§12.1/packages-->

```toml
[package]
name = "inventory"
version = "0.1.0"
edition = "2026"
uni = ">=0.1"

[features]
experimental = true

[dependencies]
json = { git = "https://github.com/ana/uni-json", version = "1.2.0" }
nightly = { git = "https://github.com/ana/uni-nightly", rev = "main" }
shared = { path = "../shared" }
```

```uni
import pkg json                 // json.uni at the package's root: json.parse(...)
import pkg json.parser          // parser.uni in the package: parser.number(...)
import json_tools.format        // no `pkg`: json_tools/format.uni in this project
```

- `edition` names the edition the package's files are checked in, and every
  file of a package is checked in its own package's edition, so one program
  may mix packages of different editions. A change that would stop correct
  programs from compiling, or change what they do, is made only in a new
  edition (docs/stability.md). The editions are `"2026"`. A `uni.toml`
  without `edition` means `"2026"`, the first, and a file that belongs to no
  package is checked in the newest. An edition this compiler does not know is
  an error before anything is checked, which says when a newer `uni` is
  needed. `edition = "next"` checks the package with the changes planned for
  the next edition, to try them; it may still change, and warns (W0004). <!--§12.1/edition-->
- `uni` is the oldest compiler that builds the package, written `">=X.Y"` or
  `">=X.Y.Z"`; an older compiler stops with an error naming both versions,
  before it reads the edition. A compiler made before a release, such as
  `0.2.0-rc.1`, counts as the release it leads to. `uni new` writes `edition`
  and `uni` for the compiler that runs it. <!--§12.1/uni-version-->
- `experimental = true` under `[features]` accepts the experimental parts of
  the standard library for every file of the package (section 14). It is the
  only feature. <!--§12.1/experimental-->
- `import pkg name.file` loads a file of the dependency `name` (E0507 if the
  `uni.toml` of the importing package has none); `import pkg name` loads the
  package's `name.uni`. `pkg` keeps dependencies apart from the project's own
  folders, which may have any names. Inside a package, plain imports start at
  that package's root, and `pub` decides what its users can reach. <!--§12.1/pkg-import-->
- `version` is the lowest version that works. Versions are chosen by
  **minimal version selection**: across the project and every package it
  uses, the build takes, for each dependency, the highest of the versions
  asked for. Nothing newer is chosen by itself, so a build never changes
  because someone published a release; `uni update` raises the versions
  asked for. Two different major versions of one package are an error. <!--§12.1/mvs-->
- `rev` names a branch, tag or commit for a package without releases; every
  package that asks for it must name the same commit. `path` uses a folder on
  this machine, for working on two packages together; a package with a `path`
  dependency cannot be used from git. <!--§12.1/rev-path-->
- `uni.lock`, written next to `uni.toml`, records the commit of every version
  involved and a SHA-256 hash of its files. Commit it. With the lock and the
  local cache, nothing is fetched; a cached package whose files no longer
  match its hash is refused. <!--§12.1/lock-->
- Repositories are mirrored in `$UNI_HOME/git` and each version unpacked in
  `$UNI_HOME/pkg`; `$UNI_HOME` defaults to `~/.uni`. git does the fetching, so
  private repositories work with the credentials git already has. <!--§12.1/cache-->
- `uni run`, `build`, `check` and `test` fetch what is missing on their own. <!--§12.1/fetch-->

| Command | Does <!--§12.1/commands--> |
|---|---|
| `uni new NAME` | A project folder with `main.uni` and a `uni.toml` that names the newest edition and this compiler's version |
| `uni add [NAME] URL [VERSION]` | Adds a dependency at `VERSION`, or its newest release; the name defaults to the one in the package's `uni.toml` |
| `uni add [NAME] URL --rev REV`, `uni add NAME --path DIR` | Adds an unreleased or a local dependency |
| `uni remove NAME` | Removes a dependency |
| `uni update [NAMES]` | Raises dependencies to their newest release with the same major version |
| `uni fetch` | Downloads everything in `uni.lock` |
| `uni deps` | Lists the dependencies and the versions the build uses |

Packages come from git for now; a registry of short names can be added later
as one more kind of source. <!--info-->

**Native code.** A package can carry C and C++ code of its own, compiled with
the program. <!--info-->

```toml
[native]
sources = ["c/blur.c", "c/fast.cc", "vendor/zstd/lib/common/*.c"]
include = ["c/include", "vendor/zstd/lib"]
defines = ["ZSTD_MULTITHREAD", "LEVEL=3"]
flags = ["-Wall"]
cxx_flags = ["-std=c++17"]
libraries = ["z"]

[native.target.macos]
frameworks = ["Accelerate"]
```

```uni
extern fn blur(pixels: *u8, width: i32, height: i32, radius: f32)
```

- `[native]` in the `uni.toml` of a program or a package lists C (`.c`), C++
  (`.cc`, `.cpp`, `.cxx`), Objective-C (`.m`) and Objective-C++ (`.mm`)
  sources, which are compiled and linked into every program that uses the
  package: the program itself, or a program that imports one of the package's
  files. Uni reaches them through `extern fn` and `extern struct` (section 14). <!--§12.1/native-->
- Paths are relative to the folder of the `uni.toml`, and `*` in a file name
  matches any text. `include` folders are given to the compiler as `-I`,
  `defines` as `-D` (`NAME` or `NAME=VALUE`), `flags` to every source and
  `cxx_flags` to C++ ones; `libraries` are linked with `-l`, or as files when
  they are paths, and `frameworks` with `-framework`, on Apple's systems only.
  A source that is missing, a pattern that matches nothing, an unknown key and a
  value of the wrong type are errors that name the `uni.toml`, before anything
  is compiled. <!--§12.1/native-keys-->
- `[native.target.OS]` adds to `[native]` for builds for one system: `linux`,
  `macos`, `android` or `ios`. <!--§12.1/native-target-->
- A dependency's table cannot run a program on the machine that builds: its
  `flags` and `cxx_flags` are limited to `-D`, `-U`, `-I` with a folder inside
  the package, `-W` warnings (not `-Wl,`, `-Wa,` or `-Wp,`), `-std=`, `-O`, and
  `-f` and `-m` options that only change how its code compiles; its `include`
  folders and library files are inside the package, and its `libraries` and
  `frameworks` are names. Any other flag (`-wrapper`, `-fplugin`, `-Xclang`,
  `-B`, `@file`, ...) is an error that names the package and the flag, before
  anything is compiled. The program's own package is not limited. <!--§12.1/native-dependency-->
- Each source is compiled with the program's C compiler, C++ with the C++
  compiler that goes with it (`clang++` for `clang`, `g++` for a `gcc`, `zig
  c++` for `zig cc`, or `UNI_CXX`), and with the program's flags: debug or
  optimised (an optimised build defines `NDEBUG`), `--sanitize`, `--target`,
  `--static`, `--profile`, `--cpu native` and `UNI_CFLAGS`, so that the code
  matches the program it goes into; a release build of it holds no path of the
  machine either. A source that does not compile stops the build with the
  compiler's messages. C++ links the C++ standard library unless the table says
  `cxx_runtime = false`. A static build with musl compiles C++ only with zig,
  since `musl-gcc` has no C++ compiler. <!--§12.1/native-compile-->
- The objects are kept in the build cache by compiler, flags, path and text,
  with the headers each one included, and compiled in parallel: a build compiles
  only the sources whose text, headers or flags changed, and a program whose Uni
  and native code did not change is not built at all. The library files named in
  `libraries` and the environment variables the C compiler reads (`CPATH`,
  `LIBRARY_PATH`, `SDKROOT`, `MACOSX_DEPLOYMENT_TARGET` and the like) are part of
  the key too. <!--§12.1/native-cache-->
- Modules of the standard library that are built on C libraries compile them
  the same way, from sources that come with the compiler, so that nothing has to
  be installed on any target: `font` compiles HarfBuzz and FreeType the first
  time a program that imports it is built with a compiler and its flags, and
  `ui` its default font, held in C arrays. <!--§12.1/native-std-->

### 12.2 Code for some systems

```uni
@target(apple) import apple              // loaded only for macOS and iOS

@target(apple)
fn notify(text: String) { apple.notify(text) }

@target(android)
fn notify(text: String) { android_notify(text) }

@target(else)                             // the shim, for every other system
fn notify(text: String) { print(text) }
```

- `@target(...)` on a top-level declaration or an import keeps it only when
  the program is built for one of the systems it names: `windows`, `linux`,
  `macos`, `ios` and `android`, or the groups `apple` (macOS and iOS), `unix`
  (all but Windows), `desktop` (Windows, Linux and macOS) and `mobile` (iOS
  and Android). The others are dropped before the program is checked: code in
  them is parsed but not checked, and a dropped import's module is not
  loaded. So declarations for different systems may share a name, and may
  use modules and types the others do not have. <!--§12.2/target-->
- `@target(else)` keeps a declaration when no other declaration of the same
  name in the file is kept: it is the fallback for the systems the others do
  not name. <!--§12.2/target-else-->
- A system that is not one of these names, `else` beside systems, an empty
  `@target()` and a second `@target` on one declaration are E0006. Using a
  name that was dropped for this system is E0110 (E0111 in a type), naming
  the systems it is declared for. <!--§12.2/target-errors-->
- The system is the one `--target` names, or the machine's. `uni check
  --target SYSTEM` checks the program for a system, by name or target triple,
  including those Uni cannot build for yet; `uni check --all-targets` checks
  it for every system, saying each error once. <!--§12.2/target-system-->
- `os.TARGET` is the system's name, a `str`, for small differences inside a
  function: `if os.TARGET == "windows" { ... }`. Both branches are checked
  for every system, so code that needs a module or a type of some systems
  only goes in `@target` declarations. <!--§12.2/os-target-->
- A whole file can be for some systems, by its name: `notify.macos.uni`,
  `notify.apple.uni`. `import notify` takes the file named for the system,
  else the one named for a group it is in, else `notify.uni`, the fallback
  for every system without a file of its own. The suffix is not part of the
  module's name: `import notify.macos` looks for `notify/macos.uni`, and its
  error says to write `import notify`. <!--§12.2/target-files-->

  ```
  notify.uni            // every other system
  notify.apple.uni      // macOS and iOS
  notify.windows.uni
  ```
- A module with files for some systems and no plain file has none for the
  others, and two group files for one system (`notify.unix.uni` and
  `notify.desktop.uni`, both for Linux) leave the choice unsaid: both are
  E0509 at the import, for the system checked. `uni check` on a folder checks
  the files for its system, and a file named on its own for its first
  system. <!--§12.2/target-file-errors-->

### 12.3 Assets

```
app/
  uni.toml
  main.uni
  assets/
    logo.png
    words/welcome.txt
```

```uni
@experimental import assets
@experimental import ui

const welcome = assets.text("words/welcome.txt")?    // a String
const bytes = assets.read("logo.png")?               // a List<u8>
Image(ui.asset("logo.png"), "Logo")                  // a picture, in a view
```

- A project's assets are the files in the `assets` folder at its root: the
  folder with its `uni.toml`, else the entry file's folder. A program names
  one by its path in the folder, with `/` between the parts on every system.
  Files and folders whose names start with `.` are not assets. Nothing is
  declared: saving a file there is enough. <!--§12.3/assets-->
- `std assets` reads them: `assets.read(path)` gives the bytes, and
  `assets.text(path)` the text, an error if it is not UTF-8. Both are
  `@blocking`. `assets.read_named(path)` reads a path made while the program
  runs, and gives an error when there is no such asset. <!--§12.3/assets-read-->
- `uni run`, `uni test` and `uni dev` read the folder while the program runs,
  so a changed file shows the next time it is read, without compiling again;
  `uni dev` and `--watch` start the program again when a file of the folder
  changes, is added or is removed. `uni build` puts every file of the folder
  into the executable, which reads them from itself and needs no folder
  beside it, and a file of the folder it cannot read stops the build. A
  program sees the same files either way: under `uni run` too,
  `read_named` gives an error for a path outside the folder, a folder, a
  name with an empty part or one whose part starts with `.`. <!--§12.3/assets-run-build-->
- The path given to `assets.read`, `assets.text` or `ui.asset` is checked
  when compiling, and is E0510 when it is not a string written out in the
  call (a name, or a string with `{...}` in it), when it is empty or is not a
  path inside the folder (it starts with `/`, or has a `\`, `.` or `..`
  part), when it names a folder, or when the folder has no such file, spelled
  exactly so (the case of its letters and their Unicode form count, on every
  system, whatever the file system's rules). The
  last says which file is nearest the name, when one is, with a fix that
  writes it. `read_named` is not checked. <!--§12.3/assets-errors-->
- `ui.asset(path)` is a `Picture` of an image in the folder, for `Image` and
  everywhere else a picture goes. Its path must name a PNG or JPEG file
  (`.png`, `.jpg` or `.jpeg`; E0510 otherwise). The picture is read the first time it is shown and kept; given
  only a width or only a height, an `Image` of it keeps its proportions. A
  file that cannot be read shows nothing, and the program says why once, on
  standard error. <!--§12.3/ui-asset-->
- In an editor, a string given to these functions completes to the folders
  and files of the folder (only images for `ui.asset`), one part at a time;
  hovering over it shows the file's kind and size, and an image's size in
  pixels; and going to its definition opens the file. <!--§12.3/assets-editors-->

## 13. Strings, collections and printing [std]

**Printing.** `print(value)` writes any value and a newline to standard
output through C stdio; `eprint` writes to standard error. Passing an
interpolated string directly to `print` does not allocate. Each `print` writes
its line whole: lines printed by several threads at once never mix, and the
values in the line are worked out before any of it is written, so what a call
among them prints comes first. <!--§13/print-->

| Value | Printed as <!--§13/printed-as--> |
|---|---|
| Integers | `42` |
| Floats | Shortest text that reads back exactly, always with a decimal point: `5.0`, `0.1`. Magnitudes below `1e-5` or from `1e16` up use an exponent: `1e-9` |
| `bool`, `char` | `true`, `a`; a `char` inside another value is quoted: `'a'` |
| `str`, `String` | The text itself; quoted when nested inside another value |
| Arrays, lists | `[1, 2, 3]` |
| Maps, sets | `{"ben": 28, "cy": 45}`, `{1, 2}` |
| Tuples | `(1, "a")` |
| Optionals | `Some(3)`, `None` |
| Structs | `Point { x: 3.0, y: 4.0 }` |
| Enums | `North`, `Circle(1.0)` |
| Results | `Ok(2)`, `Err(Error { message: "no" })` |
| Boxes and handles | The value they hold |

Implement `Display` to replace the default. Its one method is
`fn display(self): String`, and it is used by `print`, interpolation (with
padding, as in `"{m:<10}"`), and when the value is inside a list, map,
optional or another value being printed: <!--§13/display-->

```uni
struct Money implements Display {
    cents: i64
    fn display(self): String {
        const pad = if self.cents % 100 < 10 { "0" } else { "" }
        return "${self.cents / 100}.{pad}{self.cents % 100}"
    }
}

print([Money { cents: 5 }, Money { cents: 1205 }])   // [$0.05, $12.05]
```

**Strings.** Text is UTF-8. `.len` is the length in bytes, slicing uses byte
offsets, and `text[i]` is the byte (`u8`) at offset `i`. <!--§13/strings-->

| On `str` and `String` | <!--§13/string-methods--> |
|---|---|
| `len`, `is_empty()` | |
| `lines()`, `split(sep)`, `chars()`, `bytes()` | Iterators of views, characters or bytes |
| `trim()`, `starts_with(s)`, `ends_with(s)`, `contains(s)`, `contains_char(c)`, `find(s)`, `rfind(s)` | |
| `strip_prefix(s)`, `strip_suffix(s)` | `str?`: a view of the rest, or `None` |
| `split_once(sep)` | `(str, str)?`: views of both sides of the first `sep` |
| `take_chars(n)`, `shorten(n)` | A view of the first `n` characters; a new `String` of at most `n`, the last `…` if there were more |
| `is_char_boundary(i)`, `floor_char_boundary(i)`, `ceil_char_boundary(i)` | Whether a slice may start or end at byte `i` without cutting a character, and the nearest offsets where it may |
| `to_upper()`, `to_lower()`, `copy()` | Return a new `String`; the case of ASCII letters changes, other characters stay |
| `replace(from, to)`, `repeat(n)` | Return a new `String` |
| `to_c()` | A NUL-terminated copy for C, with `.ptr` |
| `T.parse(text)` for any numeric `T` | Returns `Result<T>`; the error message is `invalid integer: "<text>"` or `invalid number: "<text>"`. A float is decimal with a point, whatever the C locale, and one too large for its type is an error |

`String` adds `String.new()`, `push(text)`, `push_char(c)` and `clear()`.
`String.from_utf8(bytes)` checks bytes and copies them into a `Result<String>`.
A list, array or slice of text has `join(sep)`: `["a", "b"].join(", ")`. <!--§13/string-type-->

**Lists.** `List<T>.new()`, `List<T>.with_capacity(n)`,
`List<T>.filled(value, count)` (copies of `value`), `List.of(items)`, which
gives the list it takes and so the one a children block after it makes
(`List.of() { "build" }`, section 8.2), `len`, `list[i]`, `push`, `pop`, `insert`,
`remove`, `swap`, `clear`, `truncate`, `contains`, `index_of`, `first`, `last`,
`sort`, `sort_by`, `retain`, `reverse`, `iter`, and `extend(items)`, which pushes copies of
another list's elements. `sort` and `sort_by` keep equal elements in the
order they were in. `first` and `last` give an optional view of an
element, and also work on arrays and slices, as do `contains` and `index_of`,
which gives the place of the first element equal to its argument as an `i64?`.
Both take a `str` for a list of `String`. `truncate(n)` removes the elements
after the first `n`. A fixed array also has `contains`,
and `sort`, `sort_by`, `reverse` and `swap`, which reorder it in place. `sort_by(less)` takes a closure that returns
`true` when its first argument must come before its second; `retain(keep)`
removes every element for which the closure returns `false`. <!--§13/lists-->

**Maps and sets.** `Map<K, V>.new()` and the literal
`Map<String, i64> { "ana": 31, "ben": 27 }`; `Set<T>.new()` and
`Set<i64> { 1, 2 }`. Both keep insertion order, for iteration and printing. <!--§13/maps-sets-->

| Operation | Meaning <!--§13/map-ops--> |
|---|---|
| `map[key] = value` | Insert or replace |
| `map[key]` | The value; stops the program if the key is missing (every build) |
| `map.get(key)` | Optional view of the value (a copy for plain values) |
| `map.get_or_insert(key, default)` | The value's slot, inserting `default` first if missing |
| `map.remove(key)` | The removed value, as an optional |
| `map.contains(key)`, `map.clear()`, `map.len` | |
| `map.keys()`, `map.values()`, `map.entries()` | Iterators; `entries` gives `(key, value)` tuples |
| `set.insert(value)` | Whether the value was new |
| `set.contains(value)`, `set.remove(value)`, `set.clear()`, `set.len`, `set.iter()` | `remove` tells whether it was there |

Lookups take the borrowed form of the key, so a `Map<String, V>` is queried
with a `str` and nothing is allocated. `get_or_insert` and `map[key] = value`
copy the key only when they insert. Keys and set elements need `==` and a
hash: numbers other than floats, `bool`, `char`, text, and lists, tuples,
optionals, structs and enums made of them (E0130 otherwise). Maps and sets
cannot be compared with `==`. The hash of numbers and text is keyed with a
random key chosen when the program starts, so keys that all collide cannot be
worked out from outside it to slow a program down. <!--§13/keys-->

**Iterators.** `iter()` and the methods above start a chain. The steps `map`,
`filter`, `enumerate`, `take(n)` and `skip(n)` go on with it, and `count`, `sum`,
`any`, `all`, `position`, `find`, `first`, `last` or `to_list` finish it; or it
is looped over with `for`. Chains compile to plain loops. A chain goes no further
than it must: `any`, `all`, `position`, `find` and `first` stop at the value that
decides, and `take(n)` before the value after its last. The counts of `take` and
`skip` are worked out once, before the first value; one below 0 is 0.
<!--§13/iterators-->

`find(test)` gives the first value for which the closure returns `true`, `first`
and `last` the first and last value, and `position(test)` the number of values
before the one `find` would give, each as an optional. As `first` of a list does,
they give a view of a value that is still in what the chain goes through; a value
that a `map` made is the program's own. <!--§13/iterator-finds-->

`to_list()` makes a list that
owns its elements: values that still belong to what is iterated are copied, so
`map.keys().to_list()` is a `List<String>` (E0138 if they cannot be copied);
views such as the pieces of `text.split(",")` stay views. <!--§13/to-list-->

`split(sep)` gives the pieces between separators, including empty ones
(`"a,,b"` gives `"a"`, `""`, `"b"`); an empty separator stops the program.
`lines()` splits at `\n`, drops a `\r` before it, and gives no last empty
line for text that ends with `\n`. `chars()` decodes UTF-8 into `char`
values. <!--§13/split-lines-->

**Files, input and other programs.** Everything that waits on the operating
system is `@blocking` (section 21), except the `process` functions without
`_blocking`, which are async; everything that can fail returns a `Result`
whose message names the operation, the path and the reason:
`cannot read "notes.txt": No such file or directory`. Paths are `str`. Text
the system gives as bytes (arguments, environment variables, file names,
standard input, a child's output) is read with U+FFFD in place of what is not
UTF-8, so that every `String` is valid; a path, argument or variable with a
zero byte in it is refused with an error. Standard output that cannot be
written ends the program: quietly, by `SIGPIPE`, when its reader has gone;
otherwise with a message and exit status 1 when it ends. A write to any other
closed pipe is an error that the write returns. <!--§13/os-io-->

| `io` | <!--§13/io--> |
|---|---|
| `io.read_line(): String?` | The next line of standard input without its line ending; `None` at the end. `@blocking` |
| `io.read_all(): String` | The rest of standard input. `@blocking` |
| `io.write(text)`, `io.ewrite(text)` | Text to standard output or error, without a newline |
| `io.flush()` | Writes out what standard output has buffered |

| `fs` (all `@blocking`) | <!--§13/fs--> |
|---|---|
| `fs.read_text(path): Result<String>` | An error if the file is not valid UTF-8 |
| `fs.read_bytes(path): Result<List<u8>>` | |
| `fs.write_text(path, text)`, `fs.write_bytes(path, bytes)`, `fs.append_text(path, text)` | `Result<void>`; writing replaces the file, through a new file renamed over it, so that it is never seen half written |
| `fs.exists(path): bool`, `fs.is_dir(path): bool` | |
| `fs.list_dir(path): Result<List<String>>` | Entry names, sorted, without `.` and `..` |
| `fs.create_dir(path)` | `Result<void>`; creates missing parents, and an existing directory is fine |
| `fs.remove(path)`, `fs.rename(from, to)` | `Result<void>`; `remove` takes a file or an empty directory |

| `os` | <!--§13/os--> |
|---|---|
| `os.args(): [str]` | Command-line arguments |
| `os.env(name): String?` | An environment variable |
| `os.cwd(): Result<String>` | The current directory |
| `os.home()`, `os.caches()`, `os.documents()` | `Result<String>`: the home folder (`HOME`; an iOS app's container), the caches folder (`Library/Caches` on macOS and iOS, `XDG_CACHE_HOME` or `~/.cache` elsewhere) and the documents folder (`Documents`, or `XDG_DOCUMENTS_DIR`) |
| `os.peak_memory(): i64` | The most memory the program has held at once, in bytes |
| `os.TARGET: str` | The system the program is built for, as `@target` names it: `windows`, `linux`, `macos`, `ios` or `android` (section 12.2) |
| `os.exit(code)` | Ends the program at once with `code` (0 to 255), after writing out buffered output. Values are not dropped and `defer` does not run |

| `process` | <!--§13/process--> |
|---|---|
| `process.run(program, args): Task<Result<i64>>`, `process.run_blocking` | Runs `program` (found on `PATH`) with the same standard input and output, and returns its exit status; 128 plus the signal number if a signal stopped it |
| `process.output(program, args): Task<Result<String>>`, `process.output_blocking` | Runs it with standard output captured; an error if it cannot start or exits with a status other than 0 |
| `process.command(program, args): Command` | A program to set up with the methods below, which each give back the command, so they chain |
| `cmd.arg(a)`, `cmd.cwd(dir)`, `cmd.env(name, value)`, `cmd.env_remove(name)`, `cmd.clear_env()` | One more argument, the folder, and the environment, which starts as this program's |
| `cmd.stdin_text(text)`, `cmd.stdin_bytes(data)` | Input for `output` and `status`, written while the program runs and then closed |
| `cmd.stdin(how)`, `cmd.stdout(how)`, `cmd.stderr(how)` | `Stdio.Inherit`, `Stdio.Piped` or `Stdio.Null` |
| `cmd.stdin_from(mut pipe)` | Input from another child's pipe, which moves to this one: `a.stdout` feeding `b`. Such a command runs once |
| `cmd.timeout_ms(ms)` | A time limit for `output` and `status`; a program still running then is killed and waited for, and the call fails with an error that `process.is_timeout` recognizes |
| `cmd.new_process_group()`, `cmd.new_session()` | Starts the program as the leader of a process group of its own (`setpgid`), or of a new session (`setsid`) |
| `cmd.output(): Task<Result<Output>>`, `cmd.output_blocking()` | Runs to the end with standard output and error collected apart, read together so that neither fills up; standard input is empty unless given |
| `cmd.status(): Task<Result<Status>>`, `cmd.status_blocking()` | Runs to the end with this program's standard input, output and error. When the task running `output` or `status` is cancelled, the program is killed (its whole group, for a leader) and waited for |
| `cmd.spawn(): Result<Child>` | Starts it without waiting; each stream is shared unless set |
| `Output { status, stdout, stderr }`, `o.text()`, `o.error_text()` | The streams as `List<u8>`, and as text with U+FFFD where they are not UTF-8 |
| `Status { code, signal }`, `s.is_success()` | `code` as `run` gives it; `signal` is 0 unless one stopped the program. Prints as `exit status 3` or `killed by signal 9` |
| `Child { pid, stdin, stdout, stderr }` | `c.wait()`, `wait_blocking()`, `try_wait()` (`None` while it runs), `kill()`, `signal(number)`, `output()`, `output_blocking()` |
| `c.is_group_leader()`, `c.signal_group(number)`, `c.kill_group()`, `c.is_group_alive()` | The process group a child started with `new_process_group` or `new_session` leads: signalled whole, even after the child has ended |
| `c.terminate(grace_ms): Task<Result<Status>>`, `c.terminate_blocking(grace_ms)` | `SIGTERM`, then `SIGKILL` for what is left after `grace_ms` (2000 if left out), to the whole group of a leader; waits and gives how the child ended |
| `Pipe` | `p.read(max)`, `read_all()`, `read_text()`, `write(text)`, `write_bytes(data)` and their `_blocking` versions, `close()`, `is_open()`, `with_timeout(ms)`; `process.is_timeout(e)` |

| `dev` | <!--§13/dev--> |
|---|---|
| `dev.keep(value): T` | `value`; under `uni dev`, the state kept from before `main` was started again (section 19) |
| `dev.checkpoint()`, `dev.checkpoint(mut state)` | Does nothing; under `uni dev`, a point where changed code may be taken, and the state to keep |

`result ?? fallback` on a `Result<void>` runs `fallback` when there is an
error, which suits cleanup: `defer fs.remove(path) ?? print("not removed")`. <!--§13/result-coalesce-->

**Modules written in Uni.** `random`, `date`, `json`, `encoding`, `crypto`,
`regex`, `args`, `log`, `template`, `compress`, `process`, `net`, `http`,
`sqlite`, `sql`, `postgres`, `mysql`, `redis`, `bson`, `mongodb`, `file`, `path`,
`url`, `signal`, `csv`, `toml`, `uuid`, `sync`, `hash`, `watch`, `ignore`, `diff`, `fuzzy`, `protobuf`, `grpc` and `jsonschema` are ordinary Uni source, built into the compiler and
imported like the others. `docs/std/` describes each in full.
The network, process and database functions are async, with `_blocking`
versions for a `main` that is not async, tests and worker threads. <!--§13/uni-modules-->

| `random` | <!--§13/random--> |
|---|---|
| `random.int(lo, hi)`, `random.float()`, `random.coin()` | From the operating system's randomness: an integer in `lo..hi`, a float in `[0, 1)`, a `bool` |
| `random.shuffle(mut items)` | Puts a list in a random order |
| `random.seeded(seed)`, `random.new()` | A `Rng` with the same methods (`int`, `float`, `coin`, `next_u64`), reproducible from its seed |

| `date` | <!--§13/date--> |
|---|---|
| `date.now()`, `date.now_local()`, `date.unix_ms()` | The current moment, in UTC or the computer's time zone |
| `date.from_unix_ms(ms)`, `date.at_offset(ms, minutes)` | A `DateTime` for milliseconds since 1970 |
| `date.ymd(y, m, d): Result<DateTime>`, `date.parse(text): Result<DateTime>` | From parts, or ISO 8601 text such as `2024-03-09T14:05:00.250+01:00` |
| `d.year`, `d.month`, `d.day`, `d.hour`, `d.minute`, `d.second`, `d.ms`, `d.offset_min`, `d.offset_extra_ms` | Fields; `offset_extra_ms` is the part of an offset that is not whole minutes, as local mean time had |
| `d.unix_ms()`, `d.weekday()`, `d.day_of_year()`, `d.add_ms(n)`, `d.add_days(n)`, `d.to_utc()` | |
| `d.to_iso()`, `d.date_text()` | ISO 8601 text; `print(d)` shows `to_iso()` |
| `date.is_leap_year(y)`, `date.days_in_month(y, m)` | |
| `d.format(pattern)`, `date.parse_format(text, pattern)` | `strftime` directives: `%Y %m %d %H %M %S %L %b %a %z` and the others in `docs/std/date.md` |
| `d.to_rfc2822()`, `d.to_http()`, `date.parse_rfc2822(text)`, `date.parse_http(text)` | Email and HTTP dates |
| `date.zone(name)`, `date.local_zone()`, `date.zone_from_tzif(name, bytes)`, `date.zone_from_tzdata(name, bytes)`, `date.zone_from_posix(name, rule)` | A `Zone` from the IANA database (`@blocking`), a TZif file, Android's one-file database or a POSIX `TZ` rule |
| `z.at(ms)`, `z.local(y, m, d, h, mi, s, ms)`, `z.offset_min_at(ms)`, `z.offset_ms_at(ms)`, `z.abbreviation_at(ms)`, `d.in_zone(z)` | Moments as a zone's clocks show them, and back |

| `encoding` | <!--§13/encoding--> |
|---|---|
| `encoding.base64(bytes)`, `encoding.base64url(bytes)` | Standard base64 with padding; the URL-safe alphabet without it |
| `encoding.base64_decode(text): Result<List<u8>>` | Either alphabet, padding optional; text no encoder writes (alphabets mixed, misplaced or extra `=`, a bad length, bits left over) is an error |
| `encoding.hex(bytes)`, `encoding.hex_decode(text)` | Lower-case hexadecimal |

| `crypto` | <!--§13/crypto--> |
|---|---|
| `crypto.sha256(bytes)`, `crypto.sha1(bytes)` | Digests as `List<u8>`; SHA-1 only for protocols that need it |
| `crypto.hmac_sha256(key, bytes)` | A message authentication code, as for signing cookies or JWTs |
| `crypto.random_bytes(n)` | From the operating system's cryptographic generator |
| `crypto.equal(a, b)` | Compares in time that does not depend on where they differ |

| `compress` | <!--§13/compress--> |
|---|---|
| `compress.gzip(data, level)`, `compress.zlib(data, level)`, `compress.deflate(data, level)` | `Result<List<u8>>`; `level` from 0 (none) to 9 (smallest), 6 if left out |
| `compress.gzip_decode(data)`, `zlib_decode(data)`, `deflate_decode(data)`, `decode(data)` | The original bytes; `decode` takes gzip or zlib. Several gzip members one after another are read as one |
| `compress.gzip_encoder(level)`, `zlib_encoder`, `deflate_encoder` | `Result<Encoder>`, for data that arrives in pieces |
| `compress.gzip_decoder()`, `zlib_decoder`, `deflate_decoder`, `decoder` | `Result<Decoder>` |
| `e.write(data)`, `e.finish()`, `e.close()` | The bytes ready so far; the rest; ending without finishing. `finish` and `close` take the stream, which is also freed when dropped. A decoder's `finish` fails if the data ended too soon |

Compression uses the system's zlib, loaded when it is first needed like
OpenSSL (`libz.so.1`, or `/usr/lib/libz.1.dylib` on macOS; `UNI_LIBZ` names
another file). <!--§13/zlib-->

`String.from_utf8_lossy(bytes)` reads bytes as text, putting U+FFFD where
they are not UTF-8; `text.bytes().to_list()` goes the other way. <!--§13/utf8-lossy-->

| `json` | <!--§13/json--> |
|---|---|
| `json.parse(text): Result<Value>` | RFC 8259; errors give the byte offset |
| `enum Value { Null, Bool, Int, Number, Text, Array, Object }` | Objects are `Map<String, Value>` and keep their key order. A number with no fraction or exponent that fits in an `i64` is an `Int`, kept exactly; any other is a `Number` (`f64`) |
| `v.get(key)`, `v.at(i)` | A copy of a field or element, `Null` when missing, so lookups chain: `v.get("user").get("name")` |
| `v.items()`, `v.items_of(key)` | The elements of an array, or of the array in a field, as a slice, without copying |
| `v.as_text()`, `v.as_number()`, `v.as_int()`, `v.as_bool()`, `v.is_null()`, `v.has(key)`, `v.len()` | |
| `v.to_json()`, `v.pretty()` | Compact text, or indented by two spaces; `print(v)` is `to_json()`. Whole numbers inside the range of `i64` are written as integers |
| `json.object()`, `json.array()`, `json.text(s)`, `json.number(f)`, `json.int(n)`, `json.boolean(b)`; `v.set(key, value)`, `v.push(value)` | Building values |

| `regex` | <!--§13/regex--> |
|---|---|
| `regex.compile(pattern, ignore_case): Result<Regex>` | Classes, `\d \w \s \b`, anchors, groups (`(?: )`, `(?<name> )`), `\|`, greedy and lazy quantifiers, flags `(?ims)`. Matching is linear in the text (a Pike VM); errors give the byte offset |
| `re.is_match(text)`, `re.find(text): Match?`, `re.find_at(text, start)`, `re.find_all(text)`, `re.count(text)` | Leftmost-first matches, as in Perl |
| `re.replace(text, with)`, `re.replace_first`, `re.replace_with(text, f)`, `re.split(text)` | `with` may hold `$1`, `${name}`, `$$`; `replace` replaces every match, as `str.replace` does |
| `m.start()`, `m.end()`, `m.text()`, `m.group(i)`, `m.named(name)`, `m.span(i)` | A `Match` owns copies of its groups |
| `regex.escape(text)` | A pattern that matches `text` itself |

| `args` | <!--§13/args--> |
|---|---|
| `args.parser(name, about): Parser` | `p.flag(name, short, help)`, `p.option(name, short, help, default, required, many, value_name, choices)`, `p.positional(name, help, required, many, default)`, `p.command(sub)` |
| `p.parse(argv): Result<Args>`, `p.parse_or_exit(argv)`, `p.help()` | `argv` as `os.args()` gives it; `parse_or_exit` prints the help or the error and exits |
| `a.flag(name)`, `a.count(name)`, `a.get(name)`, `a.all(name)`, `a.int(name)`, `a.command()`, `a.help()` | Values by name; a name never declared is a panic |

| `log` | <!--§13/log--> |
|---|---|
| `log.new(level, json, time)`, `log.from_env()`, `log.memory()` | A `Logger` writing to standard error; set from `UNI_LOG` and `UNI_LOG_FORMAT`; keeping lines for tests |
| `l.debug(msg, fields)`, `l.info`, `l.warn`, `l.error`, `l.log(level, msg, fields)` | `fields` are `[(str, str)]`; lines are text with `key=value` or JSON |
| `l.with(fields)`, `l.is_enabled(level)`, `l.set_level(level)`, `l.lines()` | Copies share where lines go, from any thread |

| `template` | <!--§13/template--> |
|---|---|
| `template.compile(text, html): Result<Template>`, `t.render(data: json.Value): Result<String>` | `{{path}}` escaped for HTML, `{{{path}}}` raw, `{{#if}}`, `{{#unless}}`, `{{#each}}` with `{{else}}`, `{{! }}`; errors name the line |

| `file` | Everything that touches the disk is `@blocking` <!--§13/file--> |
|---|---|
| `file.open(path)`, `file.create(path)`, `file.append(path)`, `file.open_with(path, Options)` | `Result<File>`; a `File` closes when dropped |
| `f.read(max)`, `f.read_all()`, `f.read_text()`, `f.write(text)`, `f.write_bytes(data)`, `f.seek(offset, from)`, `f.sync()`, `f.lock()`, `f.try_lock()`, `f.unlock()`, `f.info()` | |
| `file.reader(f)`, `file.writer(f)` | Buffers: `r.read_line(): Result<String?>`; `w.write_line(text)`, `w.flush()`, `w.close()` |
| `file.info(path)`, `file.link_info(path)`, `file.set_mode`, `file.symlink`, `file.read_link`, `file.copy`, `file.remove_all`, `file.temp_dir`, `file.temp_file` | `Info { kind, size, modified_ms, mode }` |
| `file.real_path(path)`, `file.is_not_found(e)`, `file.is_permission_denied(e)` | The path with its links resolved; classifiers for errors of `file`, `fs` and `path` |

| `path` | <!--§13/path--> |
|---|---|
| `path.join(a, b)`, `path.join_all(parts)`, `path.normalize(p)`, `path.within(root, rel)` | Text only; `within` fails if `rel` leaves `root` |
| `path.base(p)`, `path.dir(p)`, `path.ext(p)`, `path.stem(p)`, `path.with_ext(p, e)`, `path.parts(p)`, `path.relative(from, to)`, `path.absolute(p)` | |
| `path.matches(glob, name)`, `path.glob(pattern)`, `path.walk(root, max_depth)` | `*`, `?`, `[a-z]`, `**`; `glob` and `walk` are `@blocking` and do not follow links |

| `url` | <!--§13/url--> |
|---|---|
| `url.parse(text): Result<Url>` | `Url { scheme, username, password, host, port, path, query, fragment }`; the path, query and fragment stay percent-encoded |
| `u.display()`, `u.host_port()`, `u.port_or_default()`, `u.path_segments()`, `u.query_params()`, `u.with_query(q)`, `u.resolve(reference)` | `resolve` follows RFC 3986 section 5 |
| `url.encode`, `url.encode_path`, `url.encode_form`, `url.decode`, `url.decode_form`, `url.parse_query` | `Query` keeps pairs in order: `get`, `get_all`, `add`, `set`, `remove`, `encode` |

| `signal` | <!--§13/signal--> |
|---|---|
| `signal.listen(signals)`, `signal.shutdown()` | A `Listener` that catches the signals: `receive()` (async), `receive_blocking()`, `try_receive()`, `close()` |
| `enum Signal { Interrupt, Terminate, Hangup, Quit, User1, User2, WindowChange, Alarm }` | `s.number()` is this system's number |
| `signal.ignore(s)`, `signal.reset(s)`, `signal.raise(s)`, `signal.send(pid, s)`, `signal.pid()` | |

| `watch` | <!--§13/watch--> |
|---|---|
| `watch.open(path, recursive = true, debounce_ms = 50): Result<Watcher>` | Watches a folder (with its subfolders unless `recursive` is false) or a file; `@blocking`. inotify on Linux, FSEvents on macOS (`watch.backend()`) |
| `w.receive()`, `w.receive_blocking()`, `w.close()` | A batch of changes, `List<Event>`, once none has come for `debounce_ms`, one event per path; `close` takes `w` |
| `Event { kind, path, from, is_dir }`, `enum Kind { Created, Modified, Removed, Renamed, Rescan }` | `from` is a rename's old path; `Rescan` means changes were lost and the path must be read again |

| `ignore` | <!--§13/ignore--> |
|---|---|
| `ignore.rules(text): Rules`, `r.verdict(rel, is_dir): Verdict`, `r.is_ignored(rel, is_dir)` | git's ignore syntax; `enum Verdict { Unmatched, Ignored, Kept }`, the last pattern that matches decides |
| `ignore.walk(root, Options): Result<List<Entry>>`, `ignore.repository_root(dir): String?` | `@blocking`; `.gitignore` (in a repository), `.ignore`, `.git/info/exclude`, the global file and `Options.exclude`; hidden names unless `Options.hidden`; `Entry { path, rel, kind, size, modified_ms, depth }` |

| `diff` | <!--§13/diff--> |
|---|---|
| `diff.patch(text): Patch`, `diff.patches(text): List<Patch>`, `p.to_text()` | Unified diffs as git and `diff -u` write them; never fails. `Patch { header, files }`, `FileDiff { kind, old_path, new_path, old_mode, new_mode, similarity, old_oid, new_oid, binary, hunks, ... }`, `enum Kind { Modified, Added, Deleted, Renamed, Copied }`, `Hunk { old_start, old_lines, new_start, new_lines, section, lines }`, `Line { kind, text, newline }` |
| `diff.quote_path(prefix, path)`, `diff.unquote(text)` | Paths quoted as git quotes them |

| `fuzzy` | <!--§13/fuzzy--> |
|---|---|
| `fuzzy.matcher(needle, Options): Matcher`, `m.score(haystack): Match?` | Smith-Waterman with affine gaps, frizbee's scores; `Options { max_typos, scoring }`, `Match { score, end, exact }` |
| `fuzzy.find(query, files, dirs, limit): Found` | Paths ranked as the fff file finder ranks them; `Item { path, modified_ms, changed }`, `Found { hits, total }`, `Hit { index, is_dir, score }` |

| `jsonschema` | <!--§13/jsonschema--> |
|---|---|
| `jsonschema.generate(schema, Options): Result<String>` | A Uni file of the types of a JSON Schema's `$defs`, each with `decode_name(v, at)` and `encode_name(x)`: objects as structs, enums of strings and tagged or untagged `anyOf` as enums with an `Unknown` variant, `Field<T>` for a property that may be left out or be null; `Options { header }` |

| `protobuf` | <!--§13/protobuf--> |
|---|---|
| `protobuf.Writer { data }`: `w.int`, `w.uint`, `w.sint`, `w.boolean`, `w.fixed32`, `w.fixed64`, `w.float32`, `w.float64`, `w.text`, `w.bytes`, `w.message`, `w.packed`, `w.packed_sint` | Each adds one field, `(field, value)`, in protobuf's wire format |
| `protobuf.fields(message): Result<List<Field>>` | The fields in order; `Field { number, wire, bits, data }` reads as `int64`, `int32`, `uint64`, `uint32`, `sint`, `boolean`, `float32`, `float64`, `text`, `packed`, `packed_sint`; `enum Wire { Varint, Fixed64, Bytes, Fixed32 }` |

| `grpc` | <!--§13/grpc--> |
|---|---|
| `grpc.connect(host, port, Options): Result<Client, Status>` | One HTTP/2 connection, shared by every call: in the clear, or with `tls` over TLS offering `h2` by ALPN; `Options { metadata, window, connection_window, max_frame, max_message, connect_timeout_ms, authority, tls, verify, ca_file, server_name }` |
| `c.unary(method, request, metadata, timeout_ms)`, `c.server_stream(...)`, `c.client_stream(method, metadata, timeout_ms)`, `c.bidi_stream(...): Result<Call, Status>`, `call.next(): Result<List<u8>?, Status>`, `call.send(message)`, `call.close_send()`, `call.close_and_receive()`, `call.cancel()`, `call.headers()`, `call.trailers()`, `c.close()` | Messages are bytes; every failure is a `Status { code, message }`, codes `grpc.OK` to `grpc.UNAUTHENTICATED` |
| `grpc.listen(host, port)`, `grpc.listen_tls(host, port, cert_file, key_file): Result<Server>`, `server.serve(Routes)`, `server.stop()`, `Routes.unary`, `Routes.server_stream`, `Routes.client_stream`, `Routes.bidi_stream(method, handler)`, `Sender.send(message)`, `Receiver.next()` | Handlers return a task; a method with no route answers `UNIMPLEMENTED` |

| `csv`, `toml`, `uuid`, `hash`, `sync` | <!--§13/csv-toml-uuid-hash-sync--> |
|---|---|
| `csv.parse(text, options)`, `csv.parse_table`, `csv.open(path)`, `csv.decoder()`, `csv.format_row(fields)`, `csv.format(rows)`, `csv.create(path)` | RFC 4180; `Options { delimiter, quote, comment, trim_leading_space, same_length, max_record, crlf }` |
| `toml.parse(text): Result<Value>`, `toml.encode(v)` | TOML 1.0; `enum Value { Text, Int, Float, Bool, Date, Array, Table }` with `get`, `get_path`, `at`, `as_*`, `to_date`, `to_json` |
| `uuid.v4()`, `uuid.v7()`, `uuid.v5(ns, name)`, `uuid.parse(text)` | `Uuid { bytes: [u8; 16] }`, plain, ordered, usable as a key |
| `hash.fnv1a_32`, `hash.fnv1a_64`, `hash.xxh64`, `hash.crc32`, `hash.crc32c`, `hash.bucket(key, n)` | Not for security; each has a `_text` form |
| `sync.semaphore(n)`, `sync.wait_group()` | Handles: `acquire()`, `release()`; `add(n)`, `done()`, `wait()`, each wait with a `_blocking` form |

In `net` and `http`, functions without `_blocking` are for async code and
return tasks (`await net.connect(...)`); the `_blocking` ones are `@blocking`.
Times are in milliseconds; a time limit of 0 means none. An operation that runs
out of time fails with an error that `net.is_timeout(e)` recognizes. <!--§13/net-async-->

| `net` (TCP and TLS) | <!--§13/net--> |
|---|---|
| `net.connect(host, port, timeout_ms)`, `net.connect_tls(host, port, timeout_ms)` | `Task<Result<Conn>>`; TLS checks the server's certificate against the system's trusted ones (or `SSL_CERT_FILE`) and the host name |
| `net.listen(host, port)`, `net.listen_tls(host, port, cert_file, key_file, alpn)` | `Result<Listener>`; `host` `""` listens on every address; port 0 picks a free one, kept in `l.port`; the TLS version takes PEM files, and `alpn` the protocols it chooses from |
| `l.accept(timeout_ms, handshake_timeout_ms)`, `l.close()` | `Task<Result<Conn>>`; `close` takes `l` and stops listening for every copy |
| `c.read(max)`, `c.read_all()`, `c.read_text()` | Tasks; `read` gives an empty list at the end of the stream |
| `c.write(text)`, `c.write_bytes(bytes)`, `c.finish_writing()`, `c.close()` | `close` takes `c` and ends the connection for every copy. Copies of a `Conn` or `Listener` share the socket, which is freed with the last one |
| `c.timeout_ms`, `c.with_timeout(ms)` | How long each read or write of this connection may wait |
| `c.is_idle()` | Whether the connection is open with nothing unread on it, found without waiting |
| `c.alpn()` | The protocol the TLS session agreed on with ALPN, or `""` |
| `net.start_tls(conn, host, verify, any_host, ca_file, alpn)` | TLS on a connection that is already open, which it takes; `verify` false skips the certificate check (encrypted, but the server is not proved to be `host`); `any_host` checks the certificate but not its host name; `ca_file` is a PEM file to trust instead of the system's; `alpn` names the protocols to offer, separated by commas |
| `net.connect_blocking`, `connect_tls_blocking`, `start_tls_blocking`, `l.accept_blocking`, `l.accept_plain_blocking`, `l.handshake_blocking`, `c.read_blocking`, `read_all_blocking`, `read_text_blocking`, `write_blocking`, `write_bytes_blocking` | The same, waiting on this thread |

TLS uses the system's OpenSSL (1.1 or 3), loaded when it is first needed, so
programs need no TLS library to build and run without one until they use TLS.
On macOS it is found where Homebrew or MacPorts install it; `UNI_LIBSSL` and
`UNI_LIBCRYPTO` name the library files otherwise. <!--§13/openssl-->

**HTTP servers.** Handlers are async functions:
`type Handler = fn(Request): Task<Response>`. <!--§13/http-handlers-->

```uni
import http
import json

async fn user(req: http.Request): http.Response {
    var v = json.object()
    v.set("id", json.text(req.param("id") ?? "?"))
    return http.json(200, v)
}

async fn logged(req: http.Request, next: http.Next): http.Response {
    const res = await next.run(req)
    print("{req.method} {req.target} {res.status}")
    return res
}

async fn main(): Result<void> {
    var r = http.Router {}
    r.use(logged)
    r.get("/users/:id", user)
    r.static_files("/assets", "public")
    const server = http.listen(8080, http.Config { max_body: 1048576 })?
    await server.serve(r)?
}
```

| `http` server | <!--§13/http-server--> |
|---|---|
| `http.listen(port, config, host)`, `http.listen_tls(port, cert_file, key_file, config, host)` | `Result<Server>`; every address, or `host` alone |
| `s.serve(router)`, `s.run(handler)` | Answer every connection in a task of its own until `s.stop()`; then idle connections close, the others finish their request for up to `shutdown_timeout_ms`, and `serve` returns. A handler that panics fails its request alone, with 500 (section 7) |
| `s.stop()`, `s.port()`, `s.close()`, `s.handle_one(handler)` | |
| `s.run_blocking(handler)`, `s.handle_one_blocking(handler)` | One connection at a time on this thread, with `handler: fn(Request): Response` |
| `Config { max_body, max_header, max_request_line, max_headers, max_parts, header_timeout_ms, body_timeout_ms, idle_timeout_ms, write_timeout_ms, handler_timeout_ms, tls_timeout_ms, max_connections, shutdown_timeout_ms, ws_max_message, ws_ping_ms, log }` | Defaults: 10 MiB, 64 KiB, 8 KiB, 100, 100, 10 s, 60 s, 60 s, 30 s, none, 10 s, 1024, 30 s, 16 MiB, 30 s, no log. Too large a body gets 413, too large headers or too many 431, too long a request line 414, a slow request 408, a slow handler 503; ambiguous framing (`content-length` with `transfer-encoding`, repeated lengths, obsolete line folding) gets 400 |
| `r.get(pattern, h)`, `post`, `put`, `patch`, `delete`, `any`, `route(method, pattern, h)` | Patterns are paths whose parts may be `:name` (one part) or `*name` (the rest): `/users/:id`, `/files/*path`. A path that matches with another method gets 405 and `allow`; `HEAD` uses `GET` routes |
| `r.use(middleware)` | `type Middleware = fn(Request, Next): Task<Response>`; it may answer itself or call `await next.run(req)` |
| `r.static_files(prefix, dir)` | Files under `dir`, with content types by extension; a folder serves its `index.html`; `..` and hidden names are refused |
| `r.websocket(pattern, h)`, `r.websocket_with_request(pattern, h)` | `h: fn(WebSocket): Task<void>` gets the connection after the handshake; with `_with_request`, `h: fn(Request, WebSocket): Task<void>` also gets the request that asked for it |
| `r.cors(origin)`, `r.otherwise(h)` | CORS headers and preflight answers; the handler for paths no route matches (else 404) |
| `req.method`, `req.target`, `req.version`, `req.headers`, `req.body` | The body is `List<u8>` |
| `req.path()`, `req.param(name)`, `req.query(name)`, `req.queries()`, `req.header(name)` | |
| `req.text()`, `req.json()`, `req.form()`, `req.multipart()`, `req.cookie(name)`, `req.cookies()` | Parts have `name`, `filename`, `content_type`, `headers` and `data` |
| `http.text(status, body)`, `http.html`, `http.json(status, value)`, `http.bytes(status, data, type)`, `http.empty(status)`, `http.redirect(location, status)`, `http.respond(status, body, type)` | Responses |
| `res.set_header(name, value)`, `res.set_cookie(name, value, max_age, path, http_only, secure, same_site)` | A header name that is not a token, a value or cookie with CR, LF or NUL, or a cookie part with `;`, gets 500 instead of the response, and the reason on standard error |
| `http.stream(status, type, chunks, gone)`, `http.event_stream(events, gone)`, `http.event(data, name, id)` | A body sent as pieces arrive on a `Channel<String>`, until it closes; server-sent events. The server closes the optional `gone: Channel<bool>` once the stream is over, the client having gone included, to tell the task sending the pieces to stop |

Connections stay open for more requests (HTTP/1.1 keep-alive, also several
sent at once), chunked request bodies are read, `expect: 100-continue` is
answered, and responses carry `date`, `content-length` or chunked encoding;
204, 304 and 1xx responses carry no body. <!--§13/http-keepalive-->

**HTTP clients.** <!--info-->

| `http` client | <!--§13/http-client--> |
|---|---|
| `http.get(url)`, `http.post(url, body, content_type)`, `http.send(method, url, headers, bytes)` | `Task<Result<Response>>`, on a new connection each time; `get_blocking`, `post_blocking` and `send_blocking` wait on this thread |
| `Client { timeout_ms, connect_timeout_ms, tls_timeout_ms, total_timeout_ms, max_body, max_header, max_redirects, allow_downgrade, headers, keep_alive, max_per_host, max_idle_per_host, idle_timeout_ms, verify, ca_file }` | Reuses connections to a server for later requests; defaults: 30 s per read or write, 10 s to connect, 10 s for TLS, 120 s in all, 64 MiB of body, 64 KiB of headers, 5 redirects and none from `https` to `http`, keep-alive on, 64 connections and 8 kept per server, kept for 60 s, certificates checked. `c.get`, `c.post`, `c.send(method, url, headers, bytes)`, their `_blocking` versions, and `c.close()` |
| `Response { status, headers, body }`, `r.is_success()`, `r.header(name)`, `r.text()`, `r.json()` | Header names are lower case; lookups ignore case |
| `http.send_streaming(method, url, headers, bytes)`, `c.send_streaming(...)` | `Task<Result<StreamingResponse>>` once the status and headers have come; `send_streaming_blocking` waits on this thread. `StreamingResponse { status, headers }`: `s.next()` gives each piece of the body as it arrives (`List<u8>`, a whole chunk of a chunked body) and `None` at its end; `s.next_event()` reads the body as server-sent events; `s.collect()` reads the rest into a `Response`; `s.close()` stops early. `max_body` limits the bytes streamed, `timeout_ms` each wait, and `total_timeout_ms` only the wait for the headers. A compressed body is an error, so it asks for `accept-encoding: identity` |
| `Event { name, data, id }`, `e.json()`, `EventDecoder`: `d.feed(bytes)`, `d.next(): Event?`, `d.last_id()`, `d.retry_ms()` | Server-sent events as the HTML standard reads them: `data` lines joined by `\n`, `name` `"message"` unless an `event` line says otherwise, comments and events without data skipped |
| `http.websocket(url, timeout_ms)` | Opens a `ws://` or `wss://` WebSocket |
| `ws.receive(): Task<Result<Message?>>`, `ws.send(text)`, `ws.send_bytes(data)`, `ws.ping()`, `ws.close(code)` | `enum Message { Text, Binary }`; `receive` answers pings and gives `None` once the connection has closed |
| `http.content_type_for(name)`, `http.http_date(ms)`, `http.reason(status)`, `http.is_timeout(e)` | |

Redirects (301, 302, 303, 307, 308) are followed, turning a `POST` into a
`GET` where HTTP says to. A body sent with `content-encoding: gzip` or
`deflate` is decompressed, to at most `max_body` bytes, and that header and `content-length` removed. A redirect to another server does not carry `authorization` or `cookie`. The client reads a response up to its
`content-length` or last chunk, and goes through the proxy named by
`https_proxy` or `http_proxy` (either case) with `CONNECT` for HTTPS, except
for hosts in `no_proxy` and this computer. A URL with a space or a control
character, or a host that is not a name or an IPv6 address in brackets, is an
error; the fragment is not sent. A request that met a kept connection the
server had closed is sent again on a new one only if it had not all been
written or its method is `GET`, `HEAD`, `OPTIONS`, `TRACE`, `PUT` or `DELETE`. <!--§13/http-redirects-->

**SQLite.** `import sqlite` opens databases with the system's libsqlite3,
loaded when the first one is opened, so programs need no SQLite to build. On
macOS the system's own library is used; `UNI_LIBSQLITE3` names the file
otherwise. Values reach SQL only through `?` placeholders. Each database is
one connection: in async code its statements run on a worker thread, one at
a time, in the order they were asked for. See
[docs/std/sqlite.md](docs/std/sqlite.md). <!--§13/sqlite-intro-->

```uni
import sqlite

async fn main(): Result<void> {
    const db = await sqlite.open("notes.db")?
    await db.exec("create table if not exists notes (id integer primary key, title text)")?
    await db.exec("insert into notes (title) values (?)", [sqlite.text("Groceries")])?
    for row in await db.query("select id, title from notes where title like ?", [sqlite.text("%o%")])? {
        print("{row.int("id")} {row.text("title")}")
    }
    await db.close()
}
```

| `sqlite` | <!--§13/sqlite--> |
|---|---|
| `sqlite.open(path)`, `sqlite.open_blocking(path)` | `Result<Database>`; the file is created when missing, and `":memory:"` is a database in memory |
| `db.exec(sql, params)` | `Result<Changes>`: `c.count()` rows changed, `c.last_insert_id()`; the statements of `sql` run in turn |
| `db.query(sql, params)` | `Result<List<Row>>`, from one statement |
| `db.transaction<T>(body)` | `body: fn(Tx): Task<Result<T>>` gets a `Tx` with `exec` and `query`; committed on `Ok`, rolled back on an error; gives back what `body` returns; other statements wait for it |
| `db.close()` | After the statements asked for before it; it takes `db`, and every use of a copy afterwards is an error. Without it the connection closes with the last copy |
| `db.exec_blocking`, `query_blocking`, `transaction_blocking`, `close_blocking`; `tx.exec_blocking`, `tx.query_blocking` | The same, waiting on this thread |
| `enum Value { Null, Bool, Int, Real, Text, Blob }` (`sql.Value`, `Bool` stored as 1 or 0); `sqlite.int(n)`, `sqlite.real(x)`, `sqlite.text(s)`, `sqlite.blob(bytes)`, `sqlite.boolean(b)` | `v.is_null()`, `v.as_int()`, `as_real()`, `as_text()`, `as_blob()`; `print(v)` shows `NULL`, the number, the text or `x'..'` |
| `row.int(name)`, `row.real(name)`, `row.text(name)`, `row.blob(name)`, `row.is_null(name)` | Converted as SQLite does: NULL is 0 or empty. Naming a column the row lacks stops the program |
| `row.get(name)`, `row.at(i)`, `row.len()`, `row.columns()`, `row.index(name)` | `Value` copies by name or position |

**SQL in common.** `import sql` holds what database modules share, so code
can be written once for any of them: `Value`, `Row`, `Changes`, `Tx`, and the
interfaces `Database` and `Executor`, with async `exec`, `query`,
`transaction` and `close` and their `_blocking` versions. `sqlite.Value`,
`Row`, `Changes` and `Tx` are these types, and `sqlite.Database` implements
the interfaces. Placeholders stay each database's own (`?`, `$1`);
`sql.numbered(text)` turns `?` into `$1`, `$2`. See
[docs/std/sql.md](docs/std/sql.md). <!--§13/sql-intro-->

| `sql` | <!--§13/sql--> |
|---|---|
| `enum Value { Null, Bool, Int, Real, Text, Blob }`; `sql.int(n)`, `real`, `text`, `blob`, `boolean`, `datetime(d)`, `json(v)`, `optional(v)` | `v.as_bool()`, `as_int()`, ...; dates, decimals and JSON are text |
| `row.bool(name)`, `int`, `real`, `text`, `blob`, `is_null`, `datetime`, `json`; the same ending in `_at(i)` | `datetime` and `json` give a `Result` |
| `Changes { rows, rowid }`, `c.count()`, `c.last_insert_id()` | `rowid` is 0 where the database does not tell it |
| `interface Database`, `interface Executor`, `Tx` | `Box<any sql.Database>` or `T: sql.Database`; a `Tx` and every `Database` are `Executor`s |

**Network database clients in common.** `postgres`, `mysql`, `redis` and `mongodb` are
made alike, following [docs/std/api-guidelines.md](docs/std/api-guidelines.md): `connect(url)`
and `connect_with(config)` give a pool, with `_blocking` versions; `parse_url(url)` reads a
URL into a `Config`, whose errors start `invalid <server> URL:`; `ping()` checks the server;
and `is_timeout(e)` tells a time limit that ran out, as `is_duplicate_key(e)` tells a unique
key broken in the three that have keys. The URL options keep each server's own names, but
the `Config` fields that mean the same are named the same, with the same type and default:
`user`, `password`, `tls` (a `net.TlsMode`: `Disable`, `Prefer`, `Require`, `VerifyCa`,
`VerifyFull`), `ca_file`, `connect_timeout_ms` (10 s), `timeout_ms` (each read or write),
`max_connections` (10), `acquire_timeout_ms` (30 s), `idle_timeout_ms` (10 min) and
`max_lifetime_ms` (1 h). Redis and MongoDB cannot agree on TLS after connecting, so they
refuse `Prefer`. <!--§13/db-clients-->

**PostgreSQL.** `import postgres` speaks PostgreSQL's protocol (version 3) over
`net`, with no libpq: SCRAM-SHA-256, MD5 and cleartext logins, TLS by
`sslmode`, values bound to `$1`, `$2` and sent apart from the statement.
A `Database` is a pool that opens connections as needed, up to
`max_connections`, and implements `sql.Database`. See
[docs/std/postgres.md](docs/std/postgres.md). <!--§13/postgres-intro-->

| `postgres` | <!--§13/postgres--> |
|---|---|
| `postgres.connect(url)`, `postgres.connect_with(config)` and their `_blocking` versions | `Result<Database>`; `postgres://user:pw@host:5432/db?sslmode=require` or `host=h dbname=d` words; other options are settings sent to the server |
| `Config { host, port, user, password, database, tls, ca_file, app_name, connect_timeout_ms, timeout_ms, query_timeout_ms, max_connections, ..., settings }` | `postgres.parse_url(text)` reads one; `sslmode` is `tls` |
| `db.exec`, `db.query`, `db.transaction`, `db.ping`, `db.close`, `_blocking` versions | As in `sql.Database`; `exec` without values runs several statements |
| `db.listen(channel)`, `db.notify(channel, payload)`; `l.receive()`, `l.close()` | `LISTEN` and `NOTIFY` |
| `postgres.sqlstate(e)`, `postgres.is_duplicate_key(e)`, `postgres.is_timeout(e)` | The SQLSTATE of an error from the server; messages also give its position, detail and hint |

**MySQL.** `import mysql` speaks the MySQL client protocol (4.1) over `net`, with no
client library, to MySQL 5.7 and later and MariaDB: `mysql_native_password`,
`caching_sha2_password` (the password over TLS, or encrypted with the server's RSA key
without it), `sha256_password` and auth switches; TLS by `ssl-mode`. Values bound to `?`
go in the binary protocol, apart from the statement. A `Database` is a pool, up to
`max_connections`, and implements `sql.Database`. See [docs/std/mysql.md](docs/std/mysql.md). <!--§13/mysql-intro-->

| `mysql` | <!--§13/mysql--> |
|---|---|
| `mysql.connect(url)`, `mysql.connect_with(config)` and their `_blocking` versions | `Result<Database>`; `mysql://user:pw@host:3306/db?ssl-mode=verify-identity&ssl-ca=ca.pem&timeout=5000` |
| `Config { host, port, user, password, database, tls, ca_file, connect_timeout_ms, timeout_ms, query_timeout_ms, max_connections, ... }`, `mysql.parse_url(url)` | `ssl-mode` is `tls`; `verify-identity` is `VerifyFull` |
| `db.exec`, `db.query`, `db.transaction`, `db.ping`, `db.close`, `_blocking` versions | As in `sql.Database`; `exec` without values runs several statements |
| `mysql.error_code(e)`, `mysql.sqlstate(e)`, `mysql.is_duplicate_key(e)`, `mysql.is_timeout(e)` | The server's error number and SQLSTATE of an error |

**Redis.** `import redis` is a client for Redis and the servers that speak its protocol,
over `net`: RESP2, or RESP3 with protocol 3. A `Client` keeps a pool of connections, so
tasks may share one. An error reply becomes the command's error, with the server's message.
See [docs/std/redis.md](docs/std/redis.md). <!--§13/redis-intro-->

| `redis` | <!--§13/redis--> |
|---|---|
| `redis.connect(url)`, `redis.connect_with(config)`, and `_blocking` | `Result<Client>`; `redis://user:pass@host:6379/2`, `rediss://` for TLS; `Config { host, port, tls, ca_file, user, password, db, app_name, protocol, connect_timeout_ms, timeout_ms, max_connections, ... }`; `redis.is_timeout(e)` |
| `r.cmd(args)`, `r.run(redis.command(args).arg_bytes(data))` | `Result<Reply>`, for any command; `enum Reply { Simple, Error, Int, Bulk, Nil, Array, Double, Bool, Big, Map, Set, Push }` |
| `r.get`, `set(key, value, ex, px, nx, xx)`, `del`, `exists`, `incr`, `incrby`, `decr`, `decrby`, `mget`, `mset`, `expire`, `ttl`, `keys`, `scan`, `scan_all`; `get_bytes`, `set_bytes` | Strings |
| `r.hget`, `hset`, `hgetall`, `hdel`, `hincrby`; `lpush`, `rpush`, `lpop`, `rpop`, `lrange`, `llen`, `blpop`, `brpop`; `sadd`, `srem`, `smembers`, `sismember`; `zadd`, `zrange`, `zrange_withscores`, `zrem`, `zscore`, `zincrby`; `publish` | Hashes, lists, sets and sorted sets, typed alike over RESP2 and RESP3 |
| `r.pipeline(p)`, `r.multi(p)`, `r.transaction(body)` | A `Pipeline` sent in one round trip; the same in `MULTI`/`EXEC`; `WATCH` on one connection, `None` when a watched key changed |
| `r.subscriber()`, `sub.subscribe(channels)`, `sub.psubscribe(patterns)`, `sub.receive(timeout_ms)` | Publish and subscribe on a connection of its own; `receive` gives `Message { channel, pattern, data }`, or `None` once closed |

**MongoDB.** `import bson` holds BSON documents, which keep their fields in order, and
`import mongodb` is a client for MongoDB 3.6 and later over `net`: OP_MSG, SCRAM-SHA-256 and
SCRAM-SHA-1 logins, TLS, and a pool of connections to a standalone server or a replica set's
primary. An error the server reports keeps its message and code. See
[docs/std/bson.md](docs/std/bson.md) and [docs/std/mongodb.md](docs/std/mongodb.md). <!--§13/mongodb-intro-->

| `bson` and `mongodb` | <!--§13/mongodb--> |
|---|---|
| `bson.doc([(name, value), ...])`, `bson.document().with(name, value)`, `bson.text(s)`, `bson.int(n)`, `bson.object(fields)`, `bson.array(items)`, ... | Building; `enum Value` has a variant for each BSON type |
| `d.get(name)`, `d.text(name)`, `d.int(name)`, `d.doc(name)`, `d.path("a.b.0")`, `d.set(name, v)`, `d.fields()` | Reading and changing |
| `bson.encode(d)`, `bson.decode(bytes)`, `bson.parse_json(text)`, `d.to_json()`, `d.to_ext_json(canonical)`, `bson.object_id()` | Bytes, Extended JSON, new ObjectIds; decoding checks every length and string |
| `mongodb.connect(url)`, `mongodb.connect_with(config)`, and `_blocking` | `Result<Client>`; `mongodb://user:pw@host:27017/db?authSource=admin&tls=true` |
| `client.database(name)`, `client.ping()`, `db.collection(name)`, `db.run_command(cmd)`, `db.list_collections()`, `db.drop_database()` | |
| `c.insert_one`, `insert_many`, `find(filter, FindOptions { sort, projection, skip, limit, batch_size, max_time_ms })`, `find_one`, `update_one`, `update_many`, `replace_one`, `delete_one`, `delete_many`, `count_documents`, `distinct`, `aggregate`, `create_index`, `drop_index`, `list_indexes`, `drop`, and `_blocking` versions | A `Cursor` fetches more with `getMore`: `while const d = await cur.next()? { }`, or `to_list()` |
| `mongodb.error_code(e)`, `mongodb.is_duplicate_key(e)`, `mongodb.is_timeout(e)` | The server's code from an error |

## 14. Unsafe code and C interop [core]

```uni
fn sum_squares(n: i64): i64 {
    unsafe {
        const buffer = alloc<i64>(n)        // *i64: nothing frees this for you
        defer free(buffer)
        var total = 0
        for i in 0..n {
            buffer[i] = i * i
            total += buffer[i]
        }
        return total
    }
}
```

Inside an `unsafe { }` block or an `unsafe fn` you may additionally: <!--§14/unsafe-ops-->

- use raw pointers: `&x` takes an address, `p.*` dereferences, `p[i]` indexes,
  `p.field` reads through the pointer, `null` is the empty pointer; <!--§14/pointers-->
- call `alloc<T>(count)` and `free(pointer)`; <!--§14/alloc-free-->
- use `Arena`: `Arena.new(bytes)`, `arena.alloc<T>(count)` and
  `arena.release()`, which frees everything at once; <!--§14/arena-ops-->
- call C functions and `extern` functions; <!--§14/c-calls-->
- cast between pointer types, and between pointers and `u64` or `i64`, with
  `as`; <!--§14/casts-->
- index a list, array, slice or text without a release build's bounds check,
  with `x.get_unchecked(i)` and `x.get_unchecked(a..b)`. <!--§14/get-unchecked-->

Raw pointers are never checked, in any build. Calling an `unsafe fn` requires
an `unsafe` block (E0602); the operations above outside one are E0601. Pointer
types, `null` and comparing pointers need no `unsafe`. <!--§14/unchecked-->

`x.get_unchecked(i)` is `x[i]` and `x.get_unchecked(a..b)` (or `a..=b`) is
`x[a..b]`: the same element, which may be read, assigned, changed with `+=` or
named with `mut` wherever `x[i]` may, and the same view. A release build does not
check their bounds, and one out of bounds is undefined behaviour, as in C. A debug
build, `uni test` and a `--checked` build check them exactly as they check
`x[i]`, so tests still stop on the mistake. They are for the few loops where the
check costs time the compiler cannot remove (section 15). <!--§14/get-unchecked-builds-->

- `alloc<T>(count)` returns uninitialized memory. Assigning through a pointer
  (`p[i] = v`, `p.field = v`) therefore never drops the value that was there,
  and the new value moves in: free what you stored with `free`, or by hand for
  owned fields. <!--§14/alloc-->
- `p.*` given to an `own` parameter, or returned, moves the value out of the
  memory, which then holds nothing: `free` it, or assign it a new value. This is
  how an owned value stored behind a pointer, such as a closure kept for a C
  callback (below), is taken back and dropped. <!--§14/pointer-move-->
- `p.field` and `p.method()` reach the value behind a pointer to a struct. <!--§14/through-pointer-->
- `Arena.new(bytes)` reserves a first block; `alloc<T>` takes aligned memory
  from it and adds blocks as needed. Nothing is freed before `release()`. <!--§14/arena-->
- A pointer prints as its address (`0x...`), or `null`. <!--§14/pointer-print-->

**C headers.** <!--info-->

```uni
import c "sqlite3.h" link "sqlite3"

fn open_db(path: str): Result<*c.sqlite3> {
    var db: *c.sqlite3 = null
    const c_path = path.to_c()
    unsafe {
        if c.sqlite3_open(c_path.ptr, &db) != c.SQLITE_OK {
            return error("cannot open {path}")
        }
    }
    return db
}
```

- `import c "header.h"` makes the header's functions, structs, enums and
  constant macros available under `c.`. Several headers share the `c`
  namespace unless renamed with `as`. <!--§14/import-c-->
- The generated C includes the header directly, so calls cost nothing.
  Signatures are read from the C compiler's own parse of the header, for the
  machine built for: a build with `--target` reads that machine's headers with
  its compiler and system root, so `--target android` reaches `android/log.h`
  and a declaration that differs by system has the target's types. <!--§14/header-direct-->
- Mapping: `int` is `i32`, `long` is `i64` (on 64-bit Linux and macOS),
  `size_t` is `u64`, `char *` is `*u8`, `double` is `f64`, `void *` is
  `*void`, enums are `i32`, a pointer to a function is an `extern fn` type
  (below), and C structs and unions keep their layout and are named `c.name`
  (a typedef's name, or the tag's). `const` is dropped. `alloc<c.name>` and
  `size_of<c.name>` work because C knows the size. A name whose type Uni
  cannot express, such as `long double` or a pointer to a variadic function, is
  E0603 where it is used. <!--§14/mapping-->
- What a header writes about a type without changing it is ignored:
  nullability qualifiers (`_Nonnull`, `_Nullable`, `_Null_unspecified`), as
  Apple's headers write them, and attributes such as `noescape`, written
  directly or through a macro. `int (* _Nonnull)(const void *, const void *)`
  is `extern fn(*void, *void): i32`. A function that does not return, such as
  `exit`, is called as any other. A block (`int (^)(int)`) and a function
  pointer with another calling convention (`ms_abi`) cannot be expressed: E0603
  where they are used, while the header's other declarations still
  work. <!--§14/c-annotations-->
- A C struct or union the headers define is a plain value, like a plain Uni
  struct: it is passed to and returned from C functions by value, kept in
  variables, fields and collections, and copied by assignment. Its fields are
  read and written as `r.origin.x` or `r.origin.x = 0.0`, nested ones too, and
  through a pointer in `unsafe` (`p.size.width`). A field Uni cannot reach (a
  bit-field, an array) is E0603 where it is used, and the others still work. It
  prints as a Uni struct does, `CGPoint { x: 1.0, y: 2.0 }`, and has no `==`
  (E0104). A struct the headers only declare (`typedef struct sqlite3
  sqlite3;`) has no known fields or size and is used behind a pointer
  (`*c.sqlite3`; E0606 by value); a typedef of a pointer to one
  (`typedef struct _XGC *GC;`) is that pointer, `*c._XGC`. A header's
  object-like macros do not change the names of a program's own: an enum's
  variant may be named as a macro the headers define (X11's `Bool`, `None`),
  unless the program also reads that macro through `c.`.
  <!--§14/c-struct-value-->
- `c.CGRect { origin: o, size: s }` makes one. A field left out is zero, as in
  C, so `c.CGRect {}` is all zeros. A struct or union with no typedef goes by its
  tag, whatever its case: `c.timeval { tv_sec: 1 }` is a `struct timeval`. The values are worked out in the order they
  are written (section 6). <!--§14/c-struct-literal-->
- Any pointer converts to `*void` without `as`, as in C. Extra arguments to a
  variadic function such as `printf` are passed as they are: numbers, `bool`
  and pointers. <!--§14/void-pointer-->
- Calling a C function requires `unsafe`. Reading a constant from a header,
  such as `c.INT_MAX`, does not. <!--§14/c-unsafe-->
- Function-like macros are not imported. Declare what you need by hand:
  `extern fn puts(text: *u8): i32`. An `extern fn` takes and returns only what
  C passes by value: numbers, `bool`, raw pointers, `extern fn` pointers and C
  structs (a header's, or an `extern struct`); it takes no `mut` or `own`
  parameters and is not generic or `async` (E0605). It needs `unsafe` to
  call. <!--§14/extern-->
- `extern struct Name { ... }` declares a struct that C lays out, for the C
  structs of an API whose headers Uni cannot read, such as Objective-C's or a
  library's that is linked but not installed with headers. Its fields are laid
  out in the order written, as the same declaration in C would be, so it can be
  passed to and returned from an `extern fn` and an `@export fn` by value, and
  sits inside another C struct. It is a Uni struct in every other way (field
  defaults, methods, literals, printing), but its fields are only what C can
  hold: the types an `extern fn` takes, and fixed arrays of them (`[u8; 16]`).
  It is not generic and has no `drop` or `copy` (E0605). <!--§14/extern-struct-->
- Headers are found beside the source file and on the C compiler's search
  path (`-I` flags in `UNI_CFLAGS` are honoured). <!--§14/header-search-->

**Callbacks: C calling Uni.** <!--info-->

```uni
import c "stdlib.h"

fn ascending(a: *void, b: *void): i32 {
    unsafe {
        const x = (a as *i64).*
        const y = (b as *i64).*
        return if x < y { -1 } else if x > y { 1 } else { 0 }
    }
}

@export("Java_com_example_App_onDraw")
fn on_draw(env: *void, this: *void, time: f64) {
    print("frame at {time}")
}

fn sort(p: *i64, n: i64) {
    unsafe {
        c.qsort(p, n as u64, 8, ascending)
    }
}
```

- `@export fn name(...)` gives a function declared at the top level of a file
  the C symbol `name`, and `@export("symbol")` another one, such as a JNI name
  that is not a Uni name. C declares and calls it as any C function, and the
  program defines the symbol; Uni calls it as any function. The symbol is a C
  identifier, not `main` and not starting with `uni_` or `fn_`, which the
  generated C uses (E0006), and no two functions export the same one
  (E0112). <!--§14/export-->
- Its parameters and result are what an `extern fn` takes, by value, and it is
  not generic or `async` and does not return a view (E0605). C reaches it with
  C's conventions even where Uni passes a large struct by pointer: the symbol is
  a small C function that calls the Uni one. <!--§14/export-signature-->
- A function C calls is synchronous: C waits for it to return. It is
  `@blocking` if it may block, as any function is (section 21), and it may
  `spawn` work and collect it with `task.wait()`, but it does not reach the
  event loop, since only async code calls async functions (E0704). A panic in it,
  or in anything it calls, ends the whole program with status 101, even in an
  HTTP server's handler (section 7): nothing unwinds through C's frames. A function C calls reports
  failure as C expects, with a status it returns, rather than with a
  panic. <!--§14/export-panic-->
- `extern fn(i32, *void): i32` is the type of a C function pointer: one word
  that may be `null`, compared with `==` and printed as an address, as a raw
  pointer is. Its parameters and result are what an `extern fn` takes. A
  header's function pointers (`int (*)(const void *, const void *)`, or a
  typedef of one) have this type, in parameters, variables and struct fields, and
  a header's function named without a call, as in `c.free`, is
  one. <!--§14/c-fn-type-->
- Where an `extern fn` type is expected, a function's name, or a closure
  literal, becomes a C function pointer, as `ascending` above. C calls it with
  nothing but its arguments, so it may not carry data: a closure that captures
  variables cannot become one, nor can a `fn` value held in a variable, which may
  hold captured data, nor a function that is generic or `async`, takes `mut` or
  `own` parameters or returns a view (E0607). Any such function qualifies,
  exported or not. <!--§14/c-fn-convert-->
- Calling a C function pointer, as `compare(a, b)`, needs `unsafe` (E0601):
  nothing checks that it is not `null`, or that the function behind it has its
  type. <!--§14/c-fn-call-->
- A callback's data travels as C's user-data argument, a `*void` that C hands
  back to it. The pattern: give C a pointer to the data (`&totals` for a callback
  that runs before the call returns; memory from `alloc` for one that C keeps)
  and turn it back into its type with `as` in a function that captures nothing.
  A closure travels the same way, inside a struct, which is how a callback gets
  state that a C function pointer cannot capture: <!--§14/c-fn-user-data-->

  ```uni
  struct Listener {
      run: fn(i32)
  }

  // The one C function for every closure: the closure is the user data.
  fn call_listener(data: *void, event: i32) {
      unsafe {
          const listener = data as *Listener
          const run = listener.run
          run(event)
      }
  }

  fn listen(e: *c.emitter, own run: fn(i32)) {
      unsafe {
          const listener = alloc<Listener>(1)
          listener.* = Listener { run: run }
          c.emitter_listen(e, call_listener, listener, release_listener)
      }
  }

  // C is done with it: the listener moves out, its closure is dropped, and the
  // memory is freed.
  fn release_listener(data: *void) {
      unsafe {
          const listener = data as *Listener
          end(listener.*)
          free(listener)
      }
  }

  fn end(own listener: Listener) {}
  ```
- A callback may come on a thread Uni did not start, such as a display link's
  or a file watcher's. There a Uni function is synchronous code, as on a worker
  thread (section 21): it may allocate, build text, print, call `@blocking`
  functions, `spawn` and `wait()`, and use `Mutex`, `RwLock`, `Atomic` and
  `Channel` handles, which is how it hands work to the rest of the program. The
  runtime keeps no per-thread state that needs setting up: a thread's starts
  empty, and is ready on C's first call. What it reaches through user data must
  be safe for threads: those handles, and plain values no other thread uses at
  the same time. A `shared` handle's count is atomic only where the compiler sees
  it cross threads (section 21), so a `shared` value reached through a pointer is
  not copied or dropped on C's thread. A callback must not run after `main` has
  returned. <!--§14/c-threads-->

**Objective-C classes.** On Apple's systems, Uni sends messages to
Objective-C objects and defines classes of its own that the runtime calls,
which is how a program uses AppKit, UIKit, Metal and the other frameworks
(`std apple` declares the common ones). <!--info-->

```uni
@framework("Foundation")
extern objc class NSString: NSObject {
    fn stringWithUTF8String(text: *u8): NSString     // a class method: no `self`
    fn length(self): u64
    @selector("stringByAppendingString:")
    fn append(self, other: NSString): NSString
}

objc class Clicker: NSView {
    count: i64 = 0

    @selector("mouseDown:")
    fn mouse_down(self, event: NSEvent) {
        self.count += 1
    }
}
```

- `extern objc class Name: Super { ... }` declares a class the runtime has. It
  lists methods without bodies: one with `self` is sent to an object, one
  without to the class. `Name` is a struct holding one reference: `copy`
  retains the object and `drop` releases it. It has no fields and is not
  generic (E0605). `@framework("AppKit")` names the framework the class is in,
  which is linked when the class is used. <!--§14/objc-extern-class-->
- A method's selector is given with `@selector("...")`. Without it, a method
  with no parameters but `self` sends its name; one with a parameter sends its
  name and a colon (`addObject:`); one with more has a name of as many parts,
  split at `_`, each followed by a colon (`insertText_replacementRange` is
  `insertText:replacementRange:`). Otherwise the selector must be written
  (E0115). <!--§14/objc-selector-->
- A method takes and returns numbers, `bool`, raw pointers, C structs and
  objects (E0605). Its parameters are borrowed. An object is passed as `Name`, or
  `Name?` where it may be `nil`. A result of type `Name` that is `nil` panics,
  and `Name?` gives `None`. A method returns an object of its own (retained)
  whatever its family, so nothing is released twice or leaked: Cocoa's `alloc`,
  `new`, `copy`, `mutableCopy` and `init` families give the caller their
  reference, and the others are retained. An `init` method takes `own self`
  (E0115), because it may return another object. Sending a message is unsafe,
  like a C call. <!--§14/objc-methods-->
- Every class has `raw()`, its object as a `*void`; `unsafe from_raw(id)`, which
  retains it; `unsafe from_owned(id)`, which takes a reference the caller owns;
  `objc_class()`, the class object; and `as_Super()` for each superclass, the
  same object as that class. A class of the same module also has its
  superclasses' methods. Declaring a method with one of those names, or `drop`
  or `copy`, is E0112. <!--§14/objc-members-->
- `objc class Name: Super, Protocol... { fields and methods }` defines a class.
  The first name after the colon is its superclass, declared with `extern objc
  class` (E0101). The others are protocols the class conforms to. Its fields are
  Uni values of any type. `Name.new(fields)` makes an object with them,
  calling `init`, and they are dropped when the runtime deallocates the
  object. Its methods are Uni methods whose `self` is the fields, mutable,
  and `self.object()` is the object. A method the runtime can call is
  registered under its selector, and so overrides the superclass's. Those are
  the methods with `self` that take and return what an `extern objc class`
  method does. The rest are Uni's own, unless they have `@selector`, which is
  then E0605. The runtime knows the class under a name of its own
  (`Uni_Name`, or with its module's path). It is registered the first time it
  is used. <!--§14/objc-class-->
- On other systems these declarations compile, and using one traps at run
  time. <!--§14/objc-other-systems-->

**Attributes.** <!--info-->

| Attribute | Effect <!--§14/attributes--> |
|---|---|
| `@reorder` | Lets the compiler reorder floating-point arithmetic in this function, which enables vectorising sums. Results may differ in the last digits |
| `@inline`, `@noinline` | Inlining hints |
| `@export`, `@export("symbol")` | Gives a top-level function a C symbol, its own name or the one given, so C can call it (above) |
| `@blocking` | Marks a function that may wait on I/O (section 21) |
| `@bench` | A benchmark for `uni bench`: a function with no parameters that returns nothing (section 20) |
| `@deprecated("message")`, `@deprecated("message", replace: "name")` | On any declaration, method, field or variant: each use in another file warns (W0002) with the message. With `replace`, the warning's safe fix writes `name`, which must be declared beside it (a function, type or constant of the same file, or a method, field or variant of the same type), and `uni fix` applies it. Matching a deprecated variant does not warn |
| `@experimental` | On the same: the item is not covered by the stability guarantee (docs/stability.md), and each use in another file warns (W0003) unless accepted |
| `@experimental` before `import` | This file accepts the experimental items of that module |
| `@state` | On a field of a component type: the component's own state, kept between builds (section 11.1) |
| `@memo(false)` | On a component type: its view is built whenever its parent's is, even with the same props (section 11.1) |

A `test` block may be `@serial`, `@skip_waits` and `@timeout(SECONDS)`
(section 20). Any other attribute, or one with the wrong arguments, is E0006. Arguments are
numbers and fixed strings, a named one written `name: value` as in a call. <!--§14/attribute-args-->

**What may change.** An experimental part of the standard library warns
where it is used: a whole module (`bench`, `testing`, `dev`, `mongodb`, `template`,
`signal`, `sync`, `watch`, `ignore`, `diff`, `fuzzy`, `protobuf`, `grpc`, `jsonschema`) at its import, an item marked
`@experimental` at each use. A package accepts them all with
`experimental = true` under `[features]` in its `uni.toml`, and a file
accepts one module's with `@experimental import name`. Uses in the file that
declares an item never warn, and neither do warnings in the standard library
(section 18). <!--§14/experimental-std-->

## 15. Debug and release builds [core]

Uni treats the following as bugs. A debug build stops with a message naming
the file, line and values involved. A release build stops in the same way, with
the same message, on an index out of bounds and on a `shared mut` change, which
would otherwise let safe code read or write memory it does not own, and on a
division by zero and `!` on `None`. It does not check overflow, shifts and `as`,
whose behaviour is then undefined, exactly as in C, and it leaves out `assert`. <!--§15/bugs-->

| Bug | Debug build | Release build <!--§15/traps--> |
|---|---|---|
| Index or slice out of bounds | Trap | Trap |
| Integer division or remainder by zero | Trap | Trap |
| Integer overflow with `+ - *`, `MIN / -1` or `MIN % -1` | Trap | Unchecked |
| A shift by a negative amount or by the type's width or more | Trap | Unchecked |
| `as` to a type that cannot hold the value | Trap | Unchecked |
| `opt!` on `None` | Trap | Trap |
| `assert` failing | Trap | Removed |
| Modifying a `shared mut` object while it is viewed elsewhere | Trap | Trap |

Use-after-move, dangling views, missing `match` cases, unhandled errors and
mutation of `const` data are compile errors in both builds. <!--§15/compile-errors-->

Calls nested too deeply for a thread's stack, by endless recursion or by
copying, printing or comparing a very long chain of boxes, stop the program in
every build with "stack overflow: calls are nested too deeply" and exit status
101, on the main thread and on the threads that run `spawn`. Dropping a chain
whose values each hold one box or `shared` handle to the next (a linked list)
uses no stack in proportion to its length. Any other SIGSEGV or SIGBUS, from a
fault elsewhere in memory or sent by `kill` or `raise`, ends the program by its
signal (status 139 for SIGSEGV under a shell or `uni run`), or goes to a handler
installed before the program began, as in a C program. <!--§15/stack-overflow-->

Division and remainder by zero stop with "division by zero: 7 / 0" (or `7 % 0`),
and `!` on `None` with "unwrapped `None` with `!`", in every build, because
each is one comparison next to the work it guards and a program that gets past
one without a message misbehaves far from the cause. `MIN / -1` stays unchecked
in a release build, like the other overflows (decision 0026). <!--§15/release-traps-->

**Bounds.** Every build checks `x[i]` and `x[a..b]` on lists, arrays, slices
and text, and the positions given to `insert`, `remove` and `swap`, and stops
with "index 4 is out of bounds for length 4" or "slice 1..5 is out of bounds for
length 4". The check is one comparison. In a release build, a `for i in a..b`
loop that indexes a variable by `i`, where nothing in the loop can change that
variable's length, tests the whole range once before the first pass; when it is
in bounds the loop runs without checks, and when it is not the program still
stops exactly where an index goes out of bounds, after everything before it has
run. `x.get_unchecked(i)` (section 14) is the one form a release build does not
check. <!--§15/bounds-->

**`shared mut` and views.** The compiler follows one handle at a time, so it
cannot see an object changed through one handle while something made through
another still uses it. The program checks it as it runs, in every build. The
object keeps two kinds of counters for the places inside it: <!--§15/shared-mut-checks-->

- **Changes.** Every change to a place adds one. A view kept in a variable (a
  `var` view too, wherever it points now), a `for` loop and an iterator chain
  each remember the counters of the places they depend on, and check them
  where the view is next used and before each element. Within a statement, a
  view used after something that may change the object (a call, a builtin, an
  interpolation, a step of an iterator chain) is checked again where it is
  used, and so is the element a step is given; a `defer` checks the views it
  uses when it runs. A mutable view (a `mut`
  name, a `for mut` element, a `mut` binding) takes the counters again after
  each change made through it. The program stops with
  "a `shared mut` value was changed while a view of it was still in use". <!--§15/changes-->
- **Calls.** While a call runs, what it was given of the object, to read or as
  `mut`, is counted as held: by a function, a method, a builtin such as `push`
  or `contains`, a function value or an interface method alike, and so is a
  view a borrowed closure argument uses, wherever a `var` view points then.
  While an operand of a comparison, or a part of a tuple or list, is worked
  out, what the earlier ones point into is held the same way. A change to
  something held stops the program where the change is made, with "a `shared
  mut` value was changed while a call was using it". <!--§15/calls-->
- **Handles inside objects.** A view made through a handle kept in another
  `shared mut` object, as in `outer.inner.items[0]`, depends on the place that
  holds the handle too, since replacing it may free the object; a `var` view
  as much as a `const` one, and a view into a `shared` object whose handle is
  kept in a `shared mut` one. A handle worked out by a call or an index, as in
  `bags[i].items`, is checked the same way as one in a variable, from when it
  has been worked out. <!--§15/handles-inside-->
- **Places lent as `mut`.** A call given a place inside the object as `mut`
  (a `mut` argument such as `mut bag.items`, or the object itself for a `mut
  self` method) changes it through its parameter, which no counter sees. While
  it runs, making a view of that place through a handle, as a variable, a
  `for` loop, an iterator chain or an argument, stops the program with "a
  `shared mut` value was viewed while a call was changing it". This is how a
  child that keeps a `weak mut` handle to its parent is stopped from viewing
  the parent's list while a `mut self` method of the parent clears it. Reading
  a plain value through a handle sees the changes made so far. <!--§15/lent-->

Places are told apart exactly as in section 10.3, so code the compiler accepts
through one handle is never stopped through two. <!--§15/places-->

A release build keeps these checks and leaves out each one that cannot fail.
The compiler works out what each function may change, through any handle,
following its calls. A view's check is left out when nothing that may run
while the view is in use (its function, or the innermost loop it is made in)
can change what it points into; a call's hold, when nothing the call may run
can change what is held. A function value, an interface method, C and an
`await` may run anything, and a `var` view's checks and holds are always
kept. A counter that no remaining check reads is left out, with its updates,
so an object whose views never need checking is as small as it would be in C,
and a change to it costs nothing. Leaving out a check that cannot fail changes
nothing a program does. <!--§15/release-checks-->

`uni build --release --checked` (and `uni run --release --checked`) makes an
optimised program that keeps every check in the table above, those of
`get_unchecked` included. <!--§15/checked-->

`uni run` and `uni test` build in debug mode. `uni build --release` produces
the optimised program. <!--§15/modes-->

## 16. Cost table

Every construct and what it costs in a release build. Anything not listed
costs what the equivalent C costs. <!--§16/costs-intro-->

| Construct | Time | Memory <!--§16/costs--> |
|---|---|---|
| Plain values, structs, fixed arrays, tuples | None | None |
| Function calls, methods, generics | None | One compiled copy per type used |
| Borrowed closures, trailing blocks, iterator chains | None | None |
| Views (`str`, `[T]`) | None | Pointer and length |
| `T?` of a pointer-like type | None | None |
| `T?` and `Result` of other types | Tag check | One tag |
| `String`, `List`, `Map`, `Box` | Allocation when created or grown, free when dropped | Pointer, length, capacity |
| String interpolation | None when passed to `print`; otherwise one allocation | The resulting text |
| `error("...")` | One allocation for the message, on the failure path only | The message |
| Owned closure with captures | One allocation | The captured values |
| A `List<String>` passed as `[str]` | One allocation, and a pointer and length copied per element | A view per element, until the statement ends |
| `shared` | Counter update when a handle is copied or dropped | One counter per object; a second only for types used with `weak` |
| `shared mut` checks (section 15) | Where a view could be left behind: a counter update per change, a compare where the view is used, and a count around a call given part of the object | One 32-bit counter per kind of place that needs one; none otherwise |
| `any Interface` | One indirect call per method call | One method-table pointer |
| `.copy()` | A deep copy | A second copy |
| Index and slice bounds checks (section 15) | One compare and branch; none in a `for i in a..b` loop that indexes a variable by `i`, whose range is tested once before the loop | None |
| A Uni function called by C (`@export`, or as an `extern fn` value) | One direct call from the small C function with C's conventions to the Uni one, which the C compiler may inline | None |
| Other debug checks | None in release | None in release |

## 17. How Uni becomes C [core]

The compiler emits C for the whole program and hands it to the system C
compiler: one C file for a release build, and for a debug build the same C in
one file per source file, each compiled only when its C changes
(compiler/README.md, "How a program is built"). <!--§17/whole-program-->

| Uni | C <!--§17/types--> |
|---|---|
| `i64`, `f32`, `bool` | `int64_t`, `float`, `bool` |
| `struct` | `struct` with the same field order |
| Plain `enum` | `enum` |
| `enum` with payloads | `struct { tag; union { ... }; }` |
| Read-only parameter | By value when small, otherwise a pointer the function only reads |
| `mut` parameter | `T *restrict`, or `T *` when a `shared mut` object of the program may hold a `T`, which a handle may then reach too |
| `str`, `[T]` | `struct { const T *ptr; int64_t len; }` |
| `String`, `List<T>` | `struct { T *ptr; int64_t len; int64_t cap; }` |
| Generic function | One `static` function per instantiation |
| `for i in a..b` | `for (int64_t i = a; i < b; i++)` |
| End of an owner's scope | A call to `free`, or to the type's generated drop function, which starts with the type's `drop` |
| Struct or enum with `drop` | One more field, `bool uni_live`: set by a literal, cleared by a move and by the drop |
| `shared T` | Pointer to `struct { int64_t strong; T value; }` |
| `x?` | `if (r.is_err) return ...;` |
| `List<T>.filled(value, n)` with an all-zero value | `calloc`, so pages that are never written cost no memory |
| `@reorder` function | The same function with floating-point reordering enabled for its body only |
| `extern fn(A): R` | A pointer to a C function `R (*)(A)`; a Uni function given to a header's function is a small C function of exactly the header's type that calls it |
| `@export("name") fn` | The function, and a C function bound to the symbol `name` with an assembler label that calls it, taking every parameter by value |
| `extern struct`, a header's struct | `struct` with the same field order; a header's by its own C name |

Release builds compile with full optimisation (`-O3`), and since a release
build is one C file the C compiler sees the whole program at once.
Floating-point contraction is off (`-ffp-contract=off`), which is what section
6 promises. Every function starts on a 64-byte boundary
(`-falign-functions=64`), so a hot function's speed does not depend on how much
code comes before it. Every build turns off C's type-based aliasing rules
(`-fno-strict-aliasing`), so reading memory through a pointer cast to another
type in unsafe code (section 14) reads what is there. Debug builds add the checks section 15 leaves out of a release
build, and line information that maps back to `.uni` files. <!--§17/release-flags-->

The C-parity rule is enforced by `bench/run.py`: each benchmark kernel is
written in both C and Uni, both are built with the same optimisation flags,
and the script fails if the Uni version is slower or uses more memory. <!--§17/parity-->

## 18. Diagnostics [core]

Every error has the same parts: a stable code, one sentence saying what is
wrong, the location, any second location that explains the cause, and a fix. <!--§18/parts-->

```
error[E0201]: cannot assign to `total` because it is declared `const`
  --> src/main.uni:3:5
   |
 2 |     const total = 0
   |     ----- declared immutable here
 3 |     total += 5
   |     ^^^^^ assignment here
fix: change `const` to `var` on line 2
```

The text form, exactly: <!--info-->

- Line 1 is `error[CODE]: message`. Line 2 is the location of the primary
  span, `--> file:line:col`, with the path as it was given on the command
  line. <!--§18/text-head-->
- Source lines follow in line order, each with its marker line beneath it.
  `^` marks the primary span and `-` marks a related one; the label follows
  the marker. The gutter is as wide as the largest line number shown, and the
  `-->` is indented one column more than that. <!--§18/text-lines-->
- The last part is the fix: `fix:` for a safe fix, `suggestion:` for a single
  suggestion, or `suggestions (choose one):` followed by a numbered list. An
  error with no exact edit has no fix line. <!--§18/text-fix-->
- Errors are written to standard error with one blank line between them.
  There is no summary line. The exit status is 1 when there is any error. <!--§18/text-stream-->

`uni check --json` prints one object per error, one per line: <!--§18/json-->

```json
{
  "code": "E0201",
  "severity": "error",
  "message": "cannot assign to `total` because it is declared `const`",
  "file": "src/main.uni",
  "span": { "line": 3, "col": 5, "end_col": 10 },
  "label": "assignment here",
  "source_line": "    total += 5",
  "related": [
    { "file": "src/main.uni", "line": 2, "col": 5, "end_col": 10, "note": "declared immutable here" }
  ],
  "fixes": [
    {
      "description": "change `const` to `var` on line 2",
      "confidence": "safe",
      "edits": [
        { "file": "src/main.uni", "line": 2, "col": 5, "end_col": 10, "replace": "var" }
      ]
    }
  ]
}
```

Lines and columns start at 1 and count characters; `end_col` is exclusive. An
edit with `col` equal to `end_col` inserts text. Applying every edit of one
fix produces the corrected file. <!--§18/positions-->

Rules the compiler must follow: <!--info-->

1. One problem per error. Report the root cause and suppress errors that
   follow from it. <!--§18/one-problem-->
2. Plain words. State what was expected and what was found; never expose
   compiler internals. <!--§18/plain-words-->
3. Always point at the second location when the cause is elsewhere. <!--§18/related-->
4. A fix is an exact edit. `"confidence": "safe"` fixes are always correct and
   `uni fix` applies them. `"confidence": "suggestion"` fixes need judgement;
   when there are several they are listed as numbered choices. <!--§18/exact-fix-->
5. Codes are stable. `uni explain E0201` prints a description with a
   before-and-after example. <!--§18/stable-codes-->
6. Output is deterministic: the same input gives the same errors in the same
   order. <!--§18/deterministic-->

Code ranges: <!--info-->

| Range | Area <!--§18/ranges--> |
|---|---|
| `E00xx` | Syntax and naming |
| `E01xx` | Types |
| `E02xx` | Bindings and mutability |
| `E03xx` | Ownership, moves and views |
| `E04xx` | Patterns and control flow: E0401 a `match` that misses a case, E0402 a function that does not always return, E0403 `break` or `continue` outside a loop, E0404 `?` where the failure cannot be returned, E0405 a statement a trailing block, children block or iterator closure cannot hold, E0406 `?` inside `defer`, E0407 a line of a children block that is neither an element nor `void`, E0408 a component called where no view is expected, E0409 a component changing a prop its parent sets |
| `E05xx` | Modules and imports |
| `E06xx` | Unsafe code and C interop: E0601 unsafe operation outside `unsafe`, E0602 calling an `unsafe fn`, E0603 a C name that is missing or unusable, E0604 headers that cannot be read, E0605 a type C cannot take, E0606 a C struct by value that the headers only declare, E0607 a function value that cannot be a C function pointer |
| `E07xx` | Async rules |
| `W0xxx` | Warnings |

**Warnings.** A warning has a `W` code and the same parts as an error, with
`warning[CODE]` on its first line and `"severity": "warning"` in JSON. It
points at code that is legal but almost always a mistake. It never stops a
program from building: `uni check` exits with status 0 when there are only
warnings, `uni build`, `run` and `test` show them and go on, `uni fix`
applies their safe fixes, and the language server shows them as warnings.
Warnings in the standard library are not shown. <!--§18/warnings-->

| Code | Problem | Fix offered <!--§18/warning-codes--> |
|---|---|---|
| `W0001` | An interpolation of a number on its own, as in `"\\d{4}"`, which puts `4` in the text and drops the braces | Safe: escape the braces, `\{4\}` |
| `W0002` | A use of an item marked `@deprecated`, with its message and declaration (section 14) | Safe, when the attribute names a `replace`: the other name |
| `W0003` | A use of an item marked `@experimental`, or an import of an experimental standard library module, not accepted by the package or the import (section 14) | Suggestion: `@experimental import` |
| `W0004` | A package in edition `next` (section 12.1) | None |
| `W0005` | An `assert` whose condition changes the program (section 7) | Safe: work it out in a `const` first |
| `W0006` | A task that is dropped before it has run (section 21) | Suggestions: `await` it, or `.detach()` it |

The first codes, each with a worked example in `examples/errors/`: <!--§18/first-codes-intro-->

| Code | Problem | Fix offered <!--§18/first-codes--> |
|---|---|---|
| `E0003` | A name is in the wrong case | Safe: rename every use |
| `E0110` | Unknown name | Suggestions: the closest declared name; for a name a standard library module has, `module.name` with the import |
| `E0118` | A `Result` used where its value is expected | Suggestions: add `?`, or add `?? fallback` |
| `E0201` | Assignment to a `const` | Safe: change `const` to `var` |
| `E0202` | A `mut` parameter passed without `mut` | Safe: add `mut` at the call |
| `E0301` | Use of a moved value | Suggestions: use the new owner, or `.copy()` at the move |
| `E0215` | A parameter mode that does not fit the `fn` type expected: a closure parameter written `mut` or `own` where the type lends it otherwise, or a function that changes or keeps an argument the type lends read-only | Suggestion: remove the closure's `mut` or `own`, or write the one the type says |
| `E0302` | A view type stored in a field | Suggestion: the owning type |
| `E0401` | `match` does not cover a case | Suggestion: an arm for each missing case, which stops the program |

## 19. Tooling [core]

| Command | Does <!--§19/commands--> |
|---|---|
| `uni run [--release] [--watch] [--sanitize=list] [--profile] file.uni [args]` | Build (in debug mode unless `--release`) and run; a folder means its `main.uni`. With `--watch`, build and run again whenever a file of the program changes |
| `uni dev file.uni [args]` | Run, and put changed code into the running program, keeping its state (below) |
| `uni build file.uni [--release] [--checked] [--cpu native] [-g] [--test] [-o path]` | Build an executable. `--checked` with `--release` keeps the debug checks of section 15 in the optimised program; `--cpu native` targets this machine's processor; `-g` adds debug information for a C debugger; `--test` builds the program `uni test` runs, whose tests run when it starts (the environment variable `UNI_TEST_FILTER` keeps those whose name contains its text), for debugging a test |
| `uni build file.uni [--profile] [--strip] [--static] [--target triple] [--sanitize=list]` | Build to ship or to examine (below): `--profile` (`-p`) a release build for profilers, `--strip` without symbols, `--static` with no shared libraries, `--target` for another machine, `--sanitize` with the C compiler's sanitizers |
| `uni build file.uni --emit-c [-o path]` | Write the generated C (`-o -` prints it) instead of building |
| `uni check [paths] [--json]` | Report errors and warnings without building |
| `uni test [paths] [options]` | Run `test` blocks and doc tests (section 20): `--filter TEXT`, `--jobs N`, `--timeout SECS`, `--format text\|json\|junit`, `--list`, `--fail-fast`, `--changed`, `--coverage`, `--coverage-out FILE`, `--std`, `--sanitize=LIST` |
| `uni bench [paths] [--filter text] [--format json]` | Time the `@bench` functions in a release build (section 20) |
| `uni doc [path] [-o dir] [--std]` | Write HTML documentation for the public items of a file or folder, or of the standard library |
| `uni fmt [paths] [--check]` | Rewrite files in the one canonical format; `--check` only lists them |
| `uni fix [paths]` | Apply every safe fix |
| `uni explain [CODE]` | Describe an error code, with a wrong and a corrected program; with no code, list them all |
| `uni clean` | Remove the cached builds |
| `uni lsp` | The language server, started by editors |
| `uni debugger` | Write the lldb and gdb scripts that show Uni values, and say how to load them |

Paths are files and folders, and default to the current folder. In a folder
every `.uni` file is used (folders whose names start with `.` are skipped),
and a folder that holds a `main.uni` is a program of its own, so its imports
start there unless a `uni.toml` above it says otherwise. `uni check` checks
every file as the start of a program and reports an error in a shared file
once; it does not require a `main`, since libraries and test files have
none. `uni test` on several files prints each file's name before its results
and one total at the end. Exit status is 1 when anything failed. <!--§19/paths-->

**Build speed.** Four things keep builds short: <!--§19/build-speed-->

- *The build cache.* An executable is kept under a hash of everything that
  went into it: every source file of the program (the standard library's
  included), the options, the C compiler, its flags and the environment
  variables it reads (`CPATH`, `LIBRARY_PATH`, `SDKROOT`, ...), and the `uni`
  binary. Building or running a program that has not changed compiles
  nothing. The cache is `$UNI_CACHE_DIR`, or `~/.uni/cache/build`; it keeps
  the 200 most recent builds, fewer when they take more than 1 GiB, and
  never removes what was made or used in the last ten minutes, which a
  build that is still going may need.
  `UNI_NO_CACHE=1` turns it off. Programs that import C headers
  are always built, since a header may change without the program changing. <!--§19/cache-->
- *A debug build in parts.* Each source file's C is a file of its own, kept in
  the cache as an object file by a hash of its C, so an edit compiles only the
  C that changed, and the parts that did change are compiled in parallel. The
  runtime is compiled once for each C compiler and its flags. Release builds
  are one C file, so the C compiler sees the whole program. <!--§19/parts-->
- *Only what is used.* The C given to the compiler holds the functions
  reachable from `main` (or from the tests), so importing a large module
  costs only the parts a program calls. <!--§19/reachable-->
- *No debug information by default.* Uni's own messages (panics, failed
  assertions) carry source positions without it. <!--§19/no-debug-info-->

**Output for people and for programs.** On a terminal the commands use color,
show a spinner while the C compiler runs, and end with a summary: `✓ Built
app in 0.6s (debug, 612 KB)`, `✗ 2 errors`, and for tests a line per test
with its time. Through a pipe or into a file they print exactly the plain
text this document gives, with no colors or extra lines, so scripts and tools
can rely on it. The one such line is a release build's: `built PATH (release,
588 KB)` on standard error, with `static`, the target, `stripped` or
`profile` in the parentheses when they apply. `NO_COLOR=1` removes the colors; `FORCE_COLOR=1` gives the
terminal form anywhere. Programs color their own `panic:` and `error:` lines
by the same rules. <!--§19/output-->

**The canonical format.** `uni fmt` keeps every token, comment and line break
the program was written with, and decides everything else: <!--§19/fmt-->

- Four spaces of indentation for each open block or bracket group; a line
  that continues the one before (after a trailing operator, or starting with
  `.`, `&&`, `||` or `??`) is indented one more level. What a line opens is
  indented one level past that line, and a line that starts by closing it goes
  back to that line's indentation, even when arguments go on after the
  closing bracket: `}, each: (s) => print(s))`. <!--§19/fmt-indent-->
- One space around binary operators, after `,` and `:`, and inside
  `{ ... }` on one line; none inside `( )`, `[ ]`, generic `< >`,
  `a.{x, y}`, after prefix operators, before `?` and `!` that follow a value,
  around `.` and `..`. A comment at the end of a line keeps the spaces before
  it, so aligned comments stay aligned. <!--§19/fmt-spaces-->
- At most one blank line in a row, none just inside a block, and one after
  every top-level declaration that ends with a block. <!--§19/fmt-blank-lines-->
- The lines of a multi-line string are kept exactly as written, closing
  quotes included, since their indentation is part of the text. <!--§19/fmt-multiline-->

The output is checked to hold exactly the input's tokens, so formatting never
changes what a program does; a file it cannot keep the meaning of is left
alone and reported. Formatting twice gives the same text as formatting once. <!--§19/fmt-safe-->

**Fixes.** `uni fix` applies only fixes marked safe, which never change what a
correct part of the program does (`const` to `var`, adding `mut` at a call,
adding an `import`, adding `pub` in the file that declares an item). It
checks again after each round, since one fix can make another possible, and
reports the errors left. Suggestions are never applied automatically. <!--§19/fix-->

**More than one error.** A syntax error does not stop the parser: it is
reported, and parsing carries on at the next statement, the next member of
the type, or the next declaration, so a file reports every syntax error it
has. While a program has syntax errors, only those are reported; the rest of
the checks wait until it parses. <!--§19/recovery-->

**The language server.** `uni lsp` speaks the Language Server Protocol on
standard input and output. It is the compiler itself: it finds the program a
file belongs to (the nearest `main.uni` above it whose program imports the
file, or else the file alone), reads the editor's unsaved text in place of
the files on disk, and checks the program as `uni check` does. It gives
errors as you type, with related places; formatting; each error's fixes as
code actions, the safe ones marked preferred; hover with the type and the
documentation comment of the declaration (or the plain comment above it); go to definition, into the standard library
too; references and rename across files; completion after a dot, of names in
scope and of module paths after `import`, each with its documentation comment; signature help; document and
workspace symbols; inlay hints for types that were worked out; semantic
tokens; and folding. `editors/` holds the extensions and grammars for
editors and highlighters, and `uni lsp --help` says how to start it from any
other editor. <!--§19/lsp-->

**Builds to ship and to examine.** [docs/guide/building.md](docs/guide/building.md)
and [docs/guide/profiling.md](docs/guide/profiling.md) give the details. <!--§19/ship-->

- `--sanitize=address,undefined,thread,leak` builds with the C compiler's
  sanitizers, choosing a C compiler that has their runtime libraries (clang,
  then gcc) or naming the libraries missing. `thread` excludes `address` and
  `leak`. `uni run` and `uni test` stop the program at the first report. <!--§19/sanitize-->
- `--profile` is a release build with frame pointers and the Uni line of
  every statement in its debug information. <!--§19/profile-->
- `--static` links with musl when `musl-gcc` or `zig` is installed and
  statically with glibc otherwise, on Linux only. Such an executable cannot
  load OpenSSL, SQLite or zlib: the build warns when the program imports a
  module that loads one, and using it returns an error that says so. <!--§19/static-->
- `--target TRIPLE` builds for another machine with `UNI_CC`, `zig cc`,
  clang with `UNI_SYSROOT`, `musl-gcc` or a gcc named after the triple. The
  runtime supports Linux and macOS on x86_64, aarch64 and riscv64 (Linux),
  Android and iOS; other targets, Windows among them, are refused before any C
  is compiled. A musl target is static. <!--§19/target-->
- `--target aarch64-linux-android` (or `android`) and `x86_64-linux-android`
  build for Android 10 (API level 29) and later, or the API level written
  after `android`, with the clang of the Android NDK found through
  `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, `ANDROID_NDK` or the Android SDK.
  The program is built for the system `android` (section 12.2). <!--§19/target-android-->
- `--target aarch64-apple-ios` (or `ios`) builds for iPhones and iPads, and
  `aarch64-apple-ios-sim` and `x86_64-apple-ios-sim` for the simulator, for
  iOS 16 and later, with Xcode's clang and iOS SDK (found with `xcrun`). The
  program is built for the system `ios` (section 12.2). iOS lets it start no
  other process, so `process` returns an error, and TLS returns one too, for
  now. <!--§19/target-ios-->
- `--strip` leaves out the symbols. <!--§19/strip-->
- A release build holds no path of the machine that built it and no time:
  the same source and C compiler give the same bytes from any folder. <!--§19/reproducible-->
- The `[build]` table of `uni.toml` gives `uni build` defaults: `release`,
  `checked`, `profile`, `static` and `strip` (booleans), `cpu = "native"`,
  `target` and `sanitize` (strings). Options on the command line add to them. <!--§19/build-table-->
- `uni build --app` builds a macOS application bundle, `NAME.app`, from the
  `[app]` table of `uni.toml`: `name`, `id`, `version`, `icon` (a
  square PNG, below) and `args`, the arguments the program gets when it is opened
  with none. It packages for macOS, and for Android with `--target android`
  (below); other targets are refused. On a Mac the bundle is signed, ad-hoc unless `--sign IDENTITY` or
  `[app.macos] sign` gives an identity; `--dmg` puts it in a disk image and
  `--notarize` has Apple notarize it and staples the ticket. <!--§19/app-bundle-->
- The app's icon is a PNG of any colour type and bit depth, square and at
  least 16 pixels; otherwise it is an error before the program is built. The
  bundle holds it at each size the platform shows icons at (for macOS 16 to
  1024 pixels, in `AppIcon.icns`), made from the image, which is used as it
  is at its own size. Sizes above the image's are left out, with a warning
  when it is smaller than 1024. <!--§19/app-icon-->
- `uni build --app --target android` builds an APK, `NAME.apk`, with the
  build tools and newest platform of the Android SDK (found as the NDK is) and
  Java. The program is a library, `lib/ABI/libmain.so`, for Android's own
  NativeActivity: when the app opens, its `main` runs on a thread of its own
  with the `[app]` arguments, in the app's own folder, and what it prints goes
  to the device's log under the app's name; when `main` returns the app's
  process ends. The assets folder is the APK's `assets/`. The icon is made at
  Android's five densities, or `[app.android] icon_foreground` and
  `icon_background` give an adaptive icon. `[app.android]` also takes
  `permissions`, `version_code` (by default 1.2.3 is 1002003), `code`, a `.dex` file
  of the app's own Java classes for its native code to call, and `backup`. The APK is
  signed with the debug key, made the first time in `~/.android` (or
  `ANDROID_USER_HOME`), or with `[app.android] keystore` and `key_alias`, the
  keystore's password from `UNI_ANDROID_KEYSTORE_PASSWORD`. `--static`,
  `--sign`, `--dmg` and `--notarize` are refused. <!--§19/app-android-->
- In such an app a window of `ui` is the whole screen: what is drawn reaches
  its edges, under the system's bars, and the root's content stays clear of
  them, of a camera in the screen and of the keyboard. Turning the phone, going
  away and coming back lay the same window out again with its state kept. Back
  closes what is open, and then leaves the app. <!--§19/app-android-window-->
- Touches, flicks and Android's keyboards work the controls as on iOS, and text
  the bundled fonts have no shape for is drawn with the system's fonts, emoji
  in their colours. <!--§19/app-android-hands-->
- TLS in such an app is Android's own, with the certificates the device
  trusts: no OpenSSL is needed in it. A certificate that is not trusted or
  names another host is refused with the errors of other systems. An app
  connects; it does not accept TLS connections. <!--§19/app-android-tls-->
- A finger held on text in such an app brings Android's own toolbar for editing,
  and the program hears how large the person reads and whether they asked for no
  animations. <!--§19/app-android-editing-->
- `ui.surface_picture` of an `AHardwareBuffer` of red, green, blue and alpha
  that the processor can read shows its pixels, and shows them again with each
  new `frame`. <!--§19/app-android-surface-->
- TalkBack reads and works such a window as VoiceOver does on iOS: what is in
  it in order, what is scrolled out of sight too, a dialog alone while it is
  open, and each element as what it is. <!--§19/app-android-talkback-->

**Debugging.** `uni build -g` records which Uni line every line of the
generated C came from, so `lldb` and `gdb` step through the `.uni` files,
take breakpoints in them and name them in backtraces. `uni debugger` writes
scripts for both debuggers that show a `String` as its text, a list by its
elements, a map by its size and an optional as its value or `None`. A local
`total` appears as `total_`. <!--§19/debugging-->

**Running while writing.** `uni run --watch` builds and runs the program
again whenever one of its files changes. While the program has errors they
are shown and the last good build keeps running. Its state is lost at each
restart. <!--§19/watch-->

`uni dev` keeps the program running and puts the changed code into it. The
program's functions are called through a table; a change is compiled into a
library, loaded when the program is at a safe point, and from then on calls
reach the new functions. The safe points are an idle event loop in an async
program, `time.sleep_blocking`, and `dev.checkpoint()`. A task keeps the
code it started with: a request being served finishes on the old code and
the next one gets the new. Closures and `any` values made before the change
run the new code when they are next called; a closure whose captures changed
keeps the code it was made with. <!--§19/dev-->

A change inside the body of one function is checked alone: the rest of the
program, checked when it was loaded, is kept, and only that function is
checked again, with the functions after it in its file when the change moved
their lines. Only the functions whose C changed are compiled. Any other change
(a declaration added, removed or changed, a generic function, `main`, an
`extern` or `@export` function, an import, or more than one file) checks and
generates the whole program again. Either way the code that runs, its
warnings, and the lines its panics name are those `uni run` would give for the
same files. <!--§19/dev-fast-->

`UNI_DEV_TIMINGS=1` makes `uni dev` print, after each change it takes, where
the time went: `watch` (from the file's modification time to the change being
seen), `settle` (waiting for writes to stop), `load` (reading and parsing),
`check`, `codegen`, `compile`, and `swap` (from the library being ready to its
being loaded, or to the program being started again), as one line and as
`BENCH dev_<phase>_ms=` lines, with `BENCH dev_seen_ns=` and
`BENCH dev_loaded_ns=` as wall-clock times. When the change could not be
checked alone it also says why. <!--§19/dev-timings-->

Some changes cannot be swapped in: a struct or enum whose layout changed, or
a changed `main`. Then: <!--§19/dev-restart-->

- a program that hands its state over has `main` started again in the new
  code, with that state; <!--§19/dev-handover-->
- any other program is started again from nothing. <!--§19/dev-fresh-->

Either way `uni dev` says which happened and why, as in `restarted: the type
of Counter.count changed from i64 to String`. <!--§19/dev-says-->

```uni
@experimental import dev            // an experimental module (section 14)

fn main() {
    var state = dev.keep(State {})      // the state, kept across restarts of `main`
    while state.running {
        update(mut state)
        dev.checkpoint(mut state)       // new code may be taken here
    }
}
```

`dev.keep(value)` gives back `value`, except after such a restart, when the
state the old `main` had at `dev.checkpoint(mut state)` is put into it:
fields with the same name and the same layout are carried over, a new field
keeps what `value` gave it, a field whose type changed starts again, and
nested structs are carried over field by field in the same way. What was not
kept is named. An async `main` is started again this way only when no other
task is alive at the checkpoint, since a task holds values laid out by the
old code; otherwise the program is started again from nothing. <!--§19/dev-keep-->

Outside `uni dev`, `dev.keep` is its argument and `dev.checkpoint` does
nothing; ordinary and release builds contain no table and no reload code. <!--§19/dev-outside-->

## 20. Tests [core]

```uni
test "clamp keeps values in range" {
    assert clamp(5, 0, 10) == 5
    assert clamp(42, 0, 10) == 10
}
```

A `test` block may appear in any file and may use `?`; an error fails the
test. Its name is fixed text: `{...}` in it is an error. `uni test file.uni` prints one line per test and a final count, and
exits with status 1 if any test failed: <!--§20/test-blocks-->

```
ok      clamp keeps values in range
FAILED  parse_port rejects bad input
1 passed, 1 failed
```

**Running.** Each file is built once, as a debug build, and each of its tests
runs in a process of its own, so a test that crashes or hangs fails alone.
Tests run several at a time: `--jobs N`, the number of processors by default.
Results are printed in the order the tests are written, whatever order they
finish in, each after what its test wrote, so the output is the same on every
run. On a terminal a failing test's output is shown under its name, in one
block, and a passing test's is not shown. Standard input is empty for every
test. `--fail-fast` stops at the first failure in that order. <!--§20/running-->

```uni
@serial                     // runs with no other test running
test "writes the shared file" { ... }

@timeout(5)                 // fails if it runs for more than 5 seconds
test "answers quickly" { ... }
```

`--timeout SECS` gives every test without `@timeout` a limit; a test that
reaches its limit is stopped and reported as failed, with its name. With no
limit a test may run for ever. <!--§20/timeout-->

**Skipped tests.** A test that can't check here what it is for is shown as
`skipped`, with why, and is not counted as passed. A test for other systems is
one: a test with an `@target` that leaves this system out, or in a file named
for others (section 12.2). It is not built. <!--§20/skipped-->

```
skipped the window opens: only for macos
ok      plans are read
1 passed, 0 failed, 1 skipped
```

`testing.skip(why)` ends the test that calls it, there or in a function it
calls, and says the same of it. Its type fits any place, as `panic`'s does:
<!--§20/skip-call-->

```uni
@experimental import testing

test "a job is kept" {
    const url = os.env("QUEUE_URL") ?? testing.skip("QUEUE_URL isn't set")
    ...
}
```

`@experimental import testing` brings it in, since the module is experimental
(section 14). Outside a test, or on another thread, it is a panic. As after a
failed `assert`, a `defer` it leaves behind does not run. A run whose tests
were skipped still exits with status 0. <!--info-->

**Skipping waits.** In a test marked `@skip_waits`, a sleep ends at once and
the program's clocks go ahead by as much, so code that waits is tested in no
time and still sees the time it asked for: <!--§20/skip-waits-->

```uni
@skip_waits
test "it gives up after five tries" {
    const started = time.now_ms()
    assert fetch_with_retries().is_error()              // sleeps for 15.5 seconds
    assert time.now_ms() - started >= 15_500            // which took none
}
```

`time.now_ms` and the times `date` gives both follow, and go on running as
usual between waits. Async code goes ahead to the next timer only when nothing
else can run, so tasks finish in the order they would have, and a `select`, a
`receive_timeout` or a blocking `select` keeps its time limit. A signal that
has come is taken before the clock moves. `--timeout` and `@timeout` still
count real time. <!--§20/skip-waits-order-->

The clock is the test's own, so a marked test can't start another program or
a thread (`spawn`), open a socket or watch files: nothing outside the test
would follow when the clock jumps ahead. It stops there and fails with a
message that says so, and so does a wait with no end. C code that reads the
system's clock or starts threads by itself isn't seen. <!--§20/skip-waits-outside-->

**Only what changed.** `uni test --changed` runs a test unless exactly the same
code has passed on this machine, and says how many it left out: <!--§20/changed-->

```
$ uni test --changed
ok      a plan with two steps reads both
1 passed, 0 failed, 616 unchanged (289 of them use files, the clock or other programs)
```

A test's code is all it can reach: its own, every function, constant and type
that leads to, whatever file it is in, with the runtime, the C compiler and its
flags, and the project's native code. Comments, lines that move, and code
the test doesn't reach don't count. Its attributes do. Doc tests are
left out the same way. <!--§20/changed-code-->

Every run of `uni test` keeps which tests passed, in the build cache. A failure
is never kept and takes an earlier pass back, so a test that failed runs again.
Without the option every test runs. <!--§20/changed-kept-->

It can't see a change outside the code: in a file or an asset a test reads, an
environment variable, the date or another program. So the last line says how many
of the tests left out used one of those when they passed, as far as Uni's own
library knows; what native code uses isn't counted. A file that imports a C
header is always run whole. `--changed` doesn't go with `--coverage`
or `--list`, and needs the build cache. <!--§20/changed-outside-->

`--list` prints the tests, `FILE: NAME` for several files, without building
anything. `--format json` prints one JSON object per line for each test
(`type`, `file`, `name`, `result` of `ok`, `failed`, `timeout`, `ignored` or
`skipped`, `duration_ms`, `stdout`, `stderr`, and `why` when skipped) and a last one of `type` `summary`. With
`--changed` a test left out has the `result` `unchanged`.
`--format junit` prints JUnit XML, a `testsuite` per file, for CI systems. <!--§20/list-format-->

**Doc tests.** Each ```` ```uni ```` block in a documentation comment
(section 3) is a test named `doc NAME (line N)`, where `NAME` is what the
comment documents (`area`, `Shape.area`, or `module`) and `N` the line of the
opening fence. A block without `fn main` is the body of a `test`, so it may use
`assert` and `?`; one with `fn main` is a program, which passes when it exits
with status 0. Its `import` lines may be anywhere in the block, and the module
the comment is in is imported when the block uses it by name, so blocks are
written as the module's users write code: `shapes.area(1.0)`. Only `pub` items
can be used. Each line of a block keeps its line in the file, so errors and
failures name the file and line of the comment. ```` ```uni,ignore ```` is not
built and is reported as ignored; ```` ```uni,no_run ```` is built but not run.
Blocks marked with another language, or none, are not tests. `uni test --std`
runs the standard library's doc tests. <!--§20/doc-tests-->

**Coverage.** `uni test --coverage` builds with gcc's `--coverage` and
reports, after the results, the share of each file's statements that the
tests ran, from `gcov`. `--coverage-out FILE` also writes the counts as an
lcov file, which editors and CI services read. Without gcc and gcov (or the C
compiler in `UNI_CC` and the `gcov` in `UNI_GCOV`) it stops with an error that
says which is missing. <!--§20/coverage-->

**Benchmarks.** `uni bench` builds each file that has `@bench` functions as a
release build and times them, one at a time. Each is called in batches whose
size is doubled until a batch takes a twentieth of a second, then timed batch
by batch for a second (`UNI_BENCH_MS` changes this), and the median time per
call is reported with the median absolute deviation and the fastest and
slowest batch: <!--§20/bench-->

```uni
@experimental import bench

@bench
fn sort_small() {
    var xs = bench.keep([5, 3, 8, 1])   // not known in advance, so not sorted at compile time
    xs.sort()
    _ = bench.keep(xs)                  // used, so the sorting is not left out
}
```

```
bench   sort_small                             3.7 ns/call  ± 0.0 ns  (3.6 ns .. 4.6 ns, 9880270 × 28)
```

`bench.keep(value)` gives back `value`, after telling the C compiler that
anything may read or change it; `@experimental import bench` brings it in,
since the module is experimental (section 14). A file's `@bench`
functions do not run in `uni test`. <!--§20/bench-keep-->

## 21. Async and threads [core]

```uni
import time

async fn fetch_title(own url: String): Result<String> {
    const page = await http.get(url)?           // `await x?` means `(await x)?`
    return page.title()
}

async fn main(): Result<void> {
    const task = spawn(() => count_primes(2_000_000))   // runs on a worker thread
    const title = await fetch_title("https://example.com")?
    print("{title}: {await task}")
}
```

**Tasks.** Calling an `async fn` starts a task and returns a `Task<T>` at
once, where `T` is the function's return type; the task runs the next time the
current task waits. `await task` waits for it and gives its value. `spawn(()
=> work())` runs a closure on a worker thread and also returns a `Task<T>`.
`time.sleep(ms)` returns a `Task<void>` that finishes after `ms` milliseconds. <!--§21/tasks-->

`Task<T>` is an owned handle. It moves and cannot be copied; `await` consumes
it. `task.is_done()` tells whether it has finished. `task.cancel()` consumes it
and cancels it, and dropping a task that was never awaited cancels it too. <!--§21/task-handle-->

So a call to an `async fn` that is a statement of its own does nothing, and
neither does a `time.sleep(ms)`: the task is dropped before it has run. Either
warns (W0006), as does a variable that holds a task, is never used, and whose
block never waits after it. `_ = task` drops one on purpose. <!--§21/dropped-task-->

**Scheduler.** No hidden threads: every `async fn` compiles to a state machine
(a frame holding its locals, and a function that resumes it), and all of them
run on one thread, taking turns at each `await` that has to wait. Tasks run in
the order they become ready. Worker threads, one per core, start the first
time `spawn` is called. An `await` whose task has already finished goes on
without waiting; after 128 of those in a row the task lets the loop look at its
timers, sockets and other threads first, so that a connection whose data is
always there, or a channel a thread fills faster than it is emptied, cannot
starve the other tasks. The program ends when `main` finishes; tasks still
waiting then are cancelled, even ones that are ready to run. If every task is
waiting and nothing can wake them, the program stops with a panic; a program
whose functions C may call (section 14) is not stopped, since C's thread may
still send on a channel a task waits on. <!--§21/scheduler-->

**Cancellation.** A cancelled async task stops at the `await` where it is
waiting (or before it starts). The task it was waiting for is cancelled
first; then its `defer`s run and its values are dropped, newest first, as on
a `return`. Code after that `await` does not run. A task that is waiting
stops at once, before `cancel()` (or the drop that cancels it) returns; one
that was about to run stops when its turn comes. If the task it waited for
had already finished, it takes that value first and stops at its next
`await`, so a value handed from one task to another is never lost on the way.
A channel's value is the exception: a value that reached `ch.receive()` but
was not yet taken, because the receiving task was cancelled before it went on
or the task dropped, goes back to the channel ahead of the others, and the
cancelled task stops at that `await` (or `select`) without it. So a value from
a channel is never lost, and never kept by a task that is stopping. A spawned closure cannot be interrupted; its
result is thrown away when it arrives. A timer stops counting and is freed at once.
Cleanup that must happen when a task is cancelled, such as giving a
connection back to a pool or rolling a transaction back, goes in a
`defer`. <!--§21/cancellation-->

**Where `await` goes.** Only inside an `async fn` or an async closure (E0701).
Its operand must be a task (E0708). It may appear anywhere in an expression,
including a branch of an `if` or `match` used as a value, a `match` guard and
the right side of `&&`, `||` and `??`, where it waits only if that part runs. It cannot appear in
`defer`, nor inside the place that is assigned to or passed as `mut`, as in
`items[await index()] = 1` (E0707). An `async fn` can only be called from
another `async fn` (E0704), or from a closure, which gives the task back to its
caller as in `r.get("/notes", (req) => list_notes(req, app))`; this is how a
handler reaches state, since there are no mutable globals. <!--§21/await-where-->

**Async closures.** `async (params) => body` is a closure whose body may
`await`. Its type is `fn(Params): Task<R>`: calling it starts a task. <!--§21/async-closures-->

```uni
r.get("/notes", async (req) => {
    const notes = await app.store.load()?
    return http.json(200, notes.to_json())
})
```

Each call gives the task its own copies of the arguments and of every variable
the body uses, exactly as calling an `async fn` copies its arguments, so the
task may outlive the closure and the function that made it. Handles are
copied as handles: the tasks share the object. It follows that the body cannot
change a captured variable (E0209), cannot capture a view (E0307), and cannot
capture a value that cannot be copied, such as another closure (E0138); put
shared state behind `shared mut` or a `Mutex` (section 8.2). An async closure
may be written inside a generic function; a value of a type parameter is copied with
`.copy()` like any other, so the type argument must own its data and be one
that can be copied (E0315, E0316; section 11), as for the type parameters of a
generic `async fn`. `main` may be `async fn main()` or `async fn main(): Result<void>`. <!--§21/async-closure-copies-->

**Arguments.** A task keeps its arguments until it finishes, after its caller
has moved on. So an `async fn` copies its read-only arguments when it is
called: `str` becomes a `String`, a slice `[T]` a `List<T>`, an owned value a
copy, and a `shared` handle, `Mutex` or `Channel` another handle to the same
object. Later changes by the caller do not reach the task. `own` parameters
move in without a copy. A value that cannot be copied, such as one whose type
has `drop` (section 10.7), is taken with `own`, or as a `shared` handle (E0705). An `async fn` cannot take `mut` parameters, slices of
views such as `[str]`, or borrowed closures (E0705), and it cannot return a
view. <!--§21/arguments-->

**Detached tasks.** `task.detach()` lets a task run to its end with nobody
waiting for it (dropping a task cancels it instead); its result is dropped.
A detached task still running when `main` ends is cancelled.
A handler that streams server-sent events detaches the task that produces
them. <!--§21/detach-->

**Waiting outside async code.** `task.wait()` blocks the current thread until
a task finishes and gives its result, so a `main` that is not async, a `test`
or a worker thread can collect spawned work. A task from `spawn` may be waited
for on any thread. An async task (started by a closure, since only async code
calls an `async fn` directly) is waited for on the main thread: the event loop
runs there until the task finishes, running the other tasks that are ready
meanwhile, which keep their places for the next loop if they are not done. It is
`@blocking`; in an async function write `await` instead (E0703). <!--§21/wait-->

**Network I/O.** Sockets never block the event loop: `net` and `http`
operations in async code are tasks that wait in the event loop along with
timers (in `epoll` on Linux, `poll()` elsewhere), and many connections proceed
at once on the one thread. Looking up a host name runs on a small pool of
threads of its own; connecting waits in the loop. Pipes to child processes wait
in the same loop, and so does waiting for a child to end on Linux; elsewhere a
thread of its own waits for each child. None of these takes a worker thread
from `spawn`. Writes to one connection from several tasks take turns, each sent
whole before the next begins. Each operation has a `_blocking` version for
code that is not async. <!--§21/network-->

**Threads.** A spawned closure takes no parameters, owns what it captures, and
captures and returns only values that are safe to send to another thread: owned
values without views, and `shared` (never `shared mut` or `weak`) handles
(E0706). The counts of a `shared T` change with atomic instructions only when
handles of `T` are captured by or returned from a spawned closure, or held in a
`Mutex` or `Channel`; every other `shared T` keeps plain counts. Data that
several threads change goes in a `Mutex<T>` or travels through a `Channel<T>`.
A spawned closure runs on a worker thread, where no async task, timer or wait
on a socket may start, since those belong to the event loop's thread: calling
an `async fn` or `time.sleep` in it is E0704, and starting one any other way
(through a function that returns such a task) stops the program with a panic.
Each worker thread has a stack of 8 MiB, as the main thread usually does. <!--§21/threads-->

**Mutexes.** `Mutex.new(value)` moves a value into a `Mutex<T>`, a handle with
an atomic count: like a `shared` handle it is copied, not moved, and every
copy refers to the same value, so closures on any thread may capture it.
`m.lock()` waits until no other thread holds the mutex and gives the value as
a place that may be read and changed, as in `hits.lock() += 1` or
`log.lock().push(line)`. The mutex is held until the statement that locks it
ends, including when the statement leaves early through `?`, `return` or
`break`. It is given back sooner in the head of an `if`, loop or `match`,
whether a statement or a value, in the guard of an arm and in what an `await`
waits for: there, once that expression has its value, so the branch, body or
arm can lock it again, and other tasks can while this one waits. In a `defer`
it is held until the deferred expression has run.
So nothing can keep a view into the locked value (E0713), be it the value, a
slice or `trim()` of a text in it, or a list or an optional of such views: take
a number or a `.copy()` instead. What follows `?` on an optional, as in
`m.lock().names.get(id)?.copy()`, runs with the lock still held. A `for` through
an iterator chain counts as keeping what the
chain goes through; end the chain with `.to_list()`. `lock()` needs a mutex in
a variable or field (E0712). Locking the same mutex twice in one statement, as in
`m.lock() = m.lock() * 2`, is E0158; write `m.lock() *= 2`, or take the value
in a statement of its own. In an iterator chain each element locks and
releases on its own: `items.iter().map((x) => x * rate.lock()).sum()`.
Two different mutexes may be locked in one statement, in the order it reaches
them; as in C, threads that lock the same two in opposite orders can wait for
each other forever. Locking a mutex the same thread already holds through
another handle to it is a panic instead of a hang. A thread may hold any number
of locks at once. <!--§21/mutex-->

**Channels.** `Channel<T>.new()` makes a queue that any number of tasks and
threads send to and receive from, in order. Like a mutex it is a handle, and
it holds only values that are safe to send (E0706). <!--§21/channels-->

| Method | Meaning <!--§21/channel-methods--> |
|---|---|
| `ch.send(own value)` | Adds a value; never waits. Sending on a closed channel is a panic |
| `ch.receive(): Task<T?>` | Waits for the next value without blocking; async functions only. `None` once the channel is closed and empty |
| `ch.receive_blocking(): T?` | The same, stopping the thread; `@blocking` |
| `ch.receive_timeout(ms: i64): Task<Result<T?>>` | As `receive()`, but an error once `ms` milliseconds pass with no value; async functions only |
| `ch.receive_timeout_blocking(ms: i64): Result<T?>` | The same, stopping the thread; `@blocking` |
| `ch.try_receive(): T?` | The next value if one is waiting |
| `ch.close()` | No more values; receivers get what is left, then `None` |
| `ch.is_closed(): bool` | Whether `close()` has been called; values may still be waiting |

**Receiving with a time limit.** `receive_timeout(ms)` gives `Ok(Some(value))`
for a value, `Ok(None)` once the channel is closed and empty, and an error
whose message ends in `timed out` (so `net.is_timeout(e)` is true) when `ms`
milliseconds pass first. With `ms` zero or less it only takes a value that is
already waiting. So `const reply = await replies.receive_timeout(5000)?`
passes the timeout to the caller, and `match` tells the three apart. A
receive that times out takes nothing from the channel, and a cancelled one
gives back a value it got, as `receive()` does. <!--§21/receive-timeout-->

```uni
async fn main() {
    const jobs = Channel<String>.new()
    const done = Mutex.new(0)
    var workers: List<Task<void>> = []
    for _ in 0..4 {
        workers.push(spawn(() => {
            while const url = jobs.receive_blocking() {
                fetch_blocking(url)
                done.lock() += 1
            }
        }))
    }
    for url in urls {
        jobs.send(url.copy())
    }
    jobs.close()
    while const w = workers.pop() {
        await w
    }
    print("fetched {done.lock()}")
}
```

**Select.** `select` waits for whichever of several operations finishes
first and runs that one's arm. In an async function each arm awaits a task:
a receive, a timer, an async call, any `Task`. Every task starts, in the
order written; the first to finish runs its arm, with its value bound by
`const`, and the others are cancelled before the arm's body runs. When
several have finished by the time the `select` looks, the first written
wins. <!--§21/select-->

```uni
async fn worker(jobs: Channel<String>, quit: Channel<bool>) {
    while true {
        select {
            const job = await jobs.receive() => {
                if const j = job { handle(j) } else { return }
            }
            await quit.receive() => return
            await time.sleep(30_000) => print("idle for 30 seconds")
        }
    }
}
```

A value taken from a channel is never lost: only the arm that wins keeps
its value, and a receive that loses gives a value it got back to its
channel, ahead of the others, as a cancelled receive does. A losing timer
stops counting, and a losing async call is cancelled at the `await` where it
waits, its `defer`s running. To stop waiting for work without stopping the
work, detach a task that sends its result to a channel, and select on a
receive from that channel. <!--§21/select-values-->

Outside async code, in a `@blocking` function, a `test`, a `main` that is not
async or a spawned closure, each arm receives with `ch.receive_blocking()`,
and at most one arm waits `time.sleep_blocking(ms)` as a time limit. The
thread stops until one channel has a value or is closed, or the time is up.
Only the arm that wins takes a value; every other channel is left as it
was. This `select` is `@blocking` (E0702). <!--§21/select-blocking-->

An arm is `const binding = wait => body`, `_ = wait => body` for a `Result`
that is not used, or `wait => body` for a value that is not wanted. An arm
that waits for something else, such as a call with no `await` in an async
function, is E0714, as is a second time limit or a `select` with no arms.
`select` is a keyword only at the start of a statement and before `{`; it
is still a name everywhere else. <!--§21/select-arms-->

**Read-write locks.** `RwLock.new(value)` moves a value into an `RwLock<T>`,
a handle like `Mutex<T>`. `l.read()` gives the value as a place to read, and
any number of threads may read at once; `l.write()` gives it to change, to
one thread at a time while nobody reads. Each is held until its statement
ends, with every rule of `lock()`: no view may outlive the statement
(E0713), the lock must be in a variable or field (E0712), locking the same
lock twice in one statement, even for reading, is E0158, and taking one this
thread already holds through another handle is a panic. Changing a value
reached through `read()` is E0210. <!--§21/rwlock-->

A writer that is waiting keeps new readers out, so readers that keep coming
cannot starve it; when it is done, the readers that waited meanwhile go
before the next writer, so writers cannot starve readers either. <!--§21/rwlock-fairness-->

**Atomics.** `Atomic.new(value)` makes an `Atomic<T>` for an integer type or
`bool` (E0130 for any other `T`): a handle like a mutex, whose value threads
read and change with single atomic instructions and no lock. <!--§21/atomic-->

| Method | Meaning <!--§21/atomic-methods--> |
|---|---|
| `a.load(): T` | The value |
| `a.store(value: T)` | Sets the value |
| `a.swap(value: T): T` | Sets the value and gives the one before |
| `a.compare_exchange(expected: T, new: T): bool` | Sets `new` only if the value is `expected`; whether it did |
| `a.fetch_add(n: T): T`, `a.fetch_sub(n: T): T` | Adds or subtracts `n` and gives the value before; integers only |
| `a.fetch_max(n: T): T`, `a.fetch_min(n: T): T` | Keeps the larger or smaller of the value and `n`, and gives the value before; integers only |

Every operation is sequentially consistent, C's `memory_order_seq_cst`: all
threads see all of them in one order, so an atomic can publish data written
before it, and there is no ordering to choose. `fetch_add` and `fetch_sub`
overflow as `+` and `-` do (section 15): a debug build stops, a release
build does not check. `RwLock` and `Atomic` came after the names of the
prelude were fixed, so a program's own type of either name hides the
built-in one (docs/stability.md). <!--§21/atomic-ordering-->

**Blocking.** A function that may wait on I/O or sleep is `@blocking`, and so
is any function that calls one (E0702, safe fix: add `@blocking`). A `main`
that is not async, and `test` blocks, may call blocking functions without it. An `async fn`
cannot be `@blocking` or call a blocking function (E0703), since waiting would
stop every other task; run such work with `spawn`, whose closures may block.
Blocking functions cannot be called where waiting is forbidden. <!--§21/blocking-->

**The `time` module.** <!--info-->

| Function | Meaning <!--§21/time--> |
|---|---|
| `time.sleep(ms: i64): Task<void>` | Waits without blocking; async functions only |
| `time.sleep_blocking(ms: i64)` | Stops the current thread; `@blocking` |
| `time.now_ms(): i64` | Milliseconds on a monotonic clock |
| `time.now_us(): i64` | Microseconds on the same clock |

## 22. User interfaces

Not part of this specification. A `ui` module that draws its own interface
on the GPU, from components with props, state, a `view` method and handlers, is
being designed and built as an experimental module (decisions 0013, 0014 and
0017); its design is in [docs/proposals/ui.md](docs/proposals/ui.md), and its
first milestone, headless, is built ([docs/std/ui.md](docs/std/ui.md)). The
language rules it needs, component types, are section 11.1. The module will
come back here when its API has settled, without breaking anything written
before.

## 23. Grammar summary [core]

```
program      = { import } { item }
import       = [ "@experimental" ] "import" [ "pkg" ] path [ "as" NAME ]
             | "import" path "." "{" NAME [ "as" NAME ] { "," NAME [ "as" NAME ] } "}"
             | "import" "c" STRING [ "link" STRING ] [ "as" NAME ]
item         = { attribute } [ visibility ] ( const | function | struct | enum | interface | alias )
             | test | extern | objc_class
visibility   = "pub" | "export"

const        = "const" NAME [ ":" type ] "=" expr
function     = { attribute } [ "unsafe" ] [ "async" ] "fn" NAME [ generics ]
               "(" [ param { "," param } ] ")" [ ":" return_type ] block
param        = [ "mut" | "own" ] ( "self" | NAME ":" type [ "=" expr ] )
return_type  = [ "&" [ "mut" ] ] type
generics     = "<" generic { "," generic } ">"
generic      = TYPE_NAME [ ":" path { "+" path } ]
struct       = "struct" TYPE_NAME [ generics ] [ implements ]
               "{" { { attribute } [ visibility ] ( field | function ) } "}"
enum         = "enum" TYPE_NAME [ generics ] [ implements ]
               "{" { { attribute } ( variant | [ visibility ] function ) } "}"
implements   = "implements" type { "," type }
field        = NAME ":" type [ "=" expr ]
variant      = TYPE_NAME [ "(" field { "," field } ")" ]
interface    = "interface" TYPE_NAME [ generics ] "{" { signature } "}"
signature    = { attribute } [ "async" ] "fn" NAME "(" [ param { "," param } ] ")" [ ":" return_type ]
alias        = "type" TYPE_NAME [ generics ] "=" type
test         = { attribute } "test" STRING block
extern       = "extern" ( "fn" NAME "(" [ param { "," param } ] ")" [ ":" type ] | struct | objc_class )
objc_class   = "objc" "class" TYPE_NAME [ ":" type { "," type } ] "{" { field | { attribute } function } "}"
attribute    = "@" NAME [ "(" attr_arg { "," attr_arg } ")" ]
attr_arg     = [ NAME ":" ] ( NUMBER | STRING )

type         = type_atom [ "?" ]
type_atom    = path [ "<" type { "," type } ">" ]
             | "[" type "]" | "[" type ";" expr "]"
             | "(" type { "," type } ")"
             | "fn" "(" [ fn_param { "," fn_param } ] ")" [ ":" type ]
             | "extern" "fn" "(" [ type { "," type } ] ")" [ ":" type ]
             | ( "shared" | "weak" ) [ "mut" ] type_atom
             | "*" type_atom | "any" path | "void"
fn_param     = [ "mut" | "own" ] type

block        = "{" { statement } "}"
statement    = ( "const" | "var" ) binding [ ":" type ] "=" expr
             | "mut" NAME [ ":" type ] "=" place
             | place assign_op expr
             | "if" condition block { "else" "if" condition block } [ "else" block ]
             | "while" condition block
             | "for" [ "mut" ] binding [ "," binding ] "in" expr block
             | "match" expr "{" { arm } "}"
             | "select" "{" { select_arm } "}"
             | "return" [ expr ] | "break" | "continue"
             | "defer" expr | "assert" expr | "unsafe" block
             | expr
condition    = expr | "const" binding "=" expr
arm          = pattern { "|" pattern } [ "if" expr ] "=>" arm_body
arm_body     = expr | block | place assign_op expr | "return" [ expr ] | "break" | "continue"
select_arm   = [ "const" binding "=" | "_" "=" ] expr "=>" arm_body
pattern      = [ "-" ] INT | CHAR | STRING | "true" | "false" | "_" | [ "mut" ] NAME
             | TYPE_NAME [ "(" pattern { "," pattern } ")" ]
             | "(" pattern { "," pattern } ")"
binding      = NAME | "_" | "(" binding { "," binding } ")"

place        = postfix
assign_op    = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>="

expr         = operand { binary_op operand }
             | expr "??" ( "return" [ expr ] | "break" | "continue" )
binary_op    = one of the binary operators of section 6, which gives their precedence
operand      = { "-" | "!" | "~" | "&" } postfix { "as" type }
postfix      = primary { "." NAME | "." INT | "?." NAME | "?" | "!" | ".*" | "[" expr "]"
             | [ "<" type { "," type } ">" ] "(" [ argument { "," argument } ] ")" [ trailing ] }
trailing     = block, a closure for a last parameter of type fn() or the elements of one of type List<T> (section 8.2)
primary      = literal | NAME | member | "self" | "(" expr { "," expr } ")"
             | "[" [ expr { "," expr } ] "]"
             | type "{" [ field_init { ( "," | newline ) field_init } ] "}"
             | "if" condition "{" expr "}" { "else" "if" condition "{" expr "}" }
               "else" "{" expr "}"
             | "match" expr "{" { arm } "}"
             | [ "async" ] "(" [ closure_param { "," closure_param } ] ")" "=>" closure_body
             | ( "shared" [ "mut" ] | "weak" ) expr
             | "await" expr
member       = TYPE_NAME, a variant or constructor of the type expected there (section 9.2)
field_init   = NAME ":" expr | expr [ ":" expr ]
closure_param = [ "mut" | "own" ] NAME [ ":" type ]
closure_body = expr | place assign_op expr | block
argument     = [ NAME ":" ] [ "mut" ] expr
literal      = INT | FLOAT | CHAR | STRING | C_STRING | "true" | "false" | "null"
path         = NAME { "." NAME }

STRING       = '"' { char | escape | interpolation } '"'
             | '"""' newline { line } indent '"""'
interpolation = "{" expr [ ":" format ] "}"
format       = [ "<" | ">" | "0" ] [ DIGITS ] [ "." DIGITS ] [ "x" ]
```

`NAME`, `TYPE_NAME`, `INT`, `FLOAT`, `CHAR`, `C_STRING` and `DIGITS` are the
tokens of section 3, where the rules for newlines are too. <!--info-->

**[later]** The grammar takes some forms that the compiler does not build
yet, each refused with E0900: `&mut` return types, generic interfaces,
defaults in variant fields, array sizes other than an integer literal, tuple
bindings inside tuple bindings, and tuple bindings in `if const`. <!--§23/not-yet-->

## 24. Open questions

None in this specification. Each question it used to list is decided, and the
decision recorded in [docs/decisions/](docs/decisions/README.md); user
interfaces, the one direction still open, are an experimental module whose
design is a proposal outside it ([docs/proposals/ui.md](docs/proposals/ui.md)).
A new question is raised as an issue or a proposal, not here, so that every
section of this document says what Uni does.
