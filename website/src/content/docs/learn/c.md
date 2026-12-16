---
title: Calling C
description: import c to use C headers and libraries directly, extern fn, unsafe blocks, and C strings.
sidebar:
  order: 21
---

Uni compiles to C, so calling C costs nothing extra: `import c "header.h"` includes the
header, and its functions, constants and types are reached as `c.name`.

```uni
import c "limits.h"
import c "math.h" link "m"
import c "stdlib.h"

fn main() {
    unsafe {
        print(c.abs(-42))
        print(c.sqrt(144.0))
        print(c.floor(-2.5))
        print(c.atoi(c"1234") + 1)
    }
    print(c.INT_MAX)                    // constants need no `unsafe`
}
```

- `link "m"` links a library, here the C math library.
- Calls into C go in an `unsafe` block, since the compiler cannot check what C does with
  memory. Constants from headers need no `unsafe`.
- `c"1234"` is a C string literal: bytes ending in a NUL.

## Passing Uni strings to C

C expects strings that end in a NUL byte. `.to_c()` makes one from Uni text, and `.ptr` is
its address.

```uni
import c "string.h"

fn c_length(text: str): i64 {
    const copy = text.to_c()
    unsafe {
        return c.strlen(copy.ptr) as i64
    }
}

fn main() {
    print(c_length("hello from uni"))
}
```

## Declaring a function by hand

`extern fn` declares a C function without importing its header.

```uni
extern fn toupper(ch: i32): i32

fn shout(text: str): String {
    var result = String.new()
    for byte in text.bytes() {
        unsafe {
            result.push_char(toupper(byte as i32) as u8 as char)
        }
    }
    return result
}

fn main() {
    print(shout("uni calls c"))
}
```

Using a real library, such as SQLite or a graphics library, works the same way: import its
header and link it. [Native code](/guides/native-code/) covers building and linking C files
with your project, and the [reference](/reference/language/14-unsafe-code-and-c-interop/)
covers pointers, structs and callbacks.

**Try it:** call `c.pow(2.0, 16.0)` from the first example.
