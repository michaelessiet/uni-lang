# Uni language reference card

Every block here is a complete program that compiles and runs with `uni run`. The full
specification is `SPEC.md` in the uni-lang repository, or the Language reference on the docs
site.

## Numbers and conversions

```uni
fn main() {
    const a: i32 = 7                    // i8 i16 i32 i64 u8 u16 u32 u64 f32 f64; plain integers are i64
    const b = a as f64 / 2.0            // `as` converts; no implicit mixing
    const big: u8 = 250
    print(big +% 10)                    // wrapping add; plain `+` overflow stops a debug build
    const million = 1_000_000
    const mask = 0xff
    print("{b:.3} {million} {mask} {mask:x} {a:04}")
    print(i64.parse("42") ?? 0)         // parse gives Result; `??` gives a fallback
}
```

## Text

```uni
fn main() {
    const s: str = "Hello, Uni"         // str: a view of text
    var owned = String.new()            // String: owned, growable
    owned.push("abc")
    owned.push_char('!')
    print(owned)
    print(s.len)
    print(s.to_upper())
    print(s.contains("Uni"))
    print(s.starts_with("He"))
    print(s.replace("Uni", "world"))
    print(s.split(", ").to_list())
    print("  padded  ".trim())
    print(s[0..5])                      // a slice by byte range
    print(s.strip_prefix("Hello") ?? s) // also strip_suffix, rfind, split_once
    print(s.shorten(6))                 // at most 6 characters: Hello…
    for line in "a\nb".lines() {
        print(line)
    }
}
```

## Collections

```uni
fn main() {
    var xs: List<i64> = [3, 1, 2]
    xs.push(5)
    xs.sort()
    print(xs)
    print(xs.contains(2))
    print(xs.pop() ?? -1)
    print(xs.index_of(2) ?? -1)         // a list of String takes a str here, as contains does
    print(xs.iter().find((x) => x > 1) ?? 0)     // also position, first, last, any, all, count, sum
    print(xs.iter().skip(1).take(2).to_list())   // steps: map, filter, enumerate, take, skip

    var ages = Map<String, i64> { "ada": 36 }
    ages["alan"] = 41
    print(ages.get("ada") ?? 0)
    for name, age in ages {
        print("{name} {age}")
    }

    var seen = Set<i64> { 1, 2 }
    seen.insert(3)
    print(seen.contains(3))

    const fixed: [u8; 3] = [1, 2, 3]    // a fixed array
    print(fixed.len)
}
```

## Control flow

```uni
fn grade(score: i64): str {
    return if score >= 90 { "A" } else if score >= 80 { "B" } else { "C" }
}

fn main() {
    for i in 0..3 {
        if i == 1 { continue }
        print(i)
    }
    var n = 0
    while n < 3 {
        n += 1
    }
    while true {                        // there is no `loop` keyword
        n -= 1
        if n == 0 { break }
    }
    print(grade(85))
    const kind = match n {
        0 => "zero"
        1 | 2 => "small"
        _ => "many"
    }
    print(kind)
    defer print("runs when main ends")
    print("last line")
}
```

## Structs, enums, interfaces

```uni
struct Account {
    owner: String
    balance: i64 = 0                    // default value

    fn new(owner: str): Account {       // no `self`: a static function
        return Account { owner: owner.copy() }
    }
    fn deposit(mut self, amount: i64) {
        self.balance += amount
    }
}

enum Event {
    Opened
    Deposited(amount: i64)
}

interface Describe {
    fn describe(self): String
}

struct Note implements Describe {
    text: String
    fn describe(self): String { return "note: {self.text}" }
}

fn main() {
    var acct = Account.new("ada")
    acct.deposit(50)
    print(acct)
    const events = [Event.Opened, Event.Deposited(50)]
    for e in events {
        match e {
            Opened => print("opened")
            Deposited(amount) => print("deposited {amount}")
        }
    }
    print(Note { text: "hi" }.describe())
}
```

## Optionals and errors

```uni
struct User {
    name: String
    email: String?
}

fn find(id: i64): User? {
    if id == 1 {
        return User { name: "ada", email: None }
    }
    return None
}

fn checked(x: i64): Result<i64> {
    if x < 0 {
        return error("negative: {x}")
    }
    return x
}

fn main(): Result<void> {
    if const u = find(1) {
        print(u.email ?? "no email")
    }
    print(find(2)?.name ?? "nobody")
    print(checked(5)?)
    match checked(-1) {
        Ok(v) => print(v)
        Err(e) => print("failed: {e.message}")
    }
}
```
