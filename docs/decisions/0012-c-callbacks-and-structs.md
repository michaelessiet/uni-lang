# 0012: C can call Uni through `@export fn` and `extern fn` pointers, and C structs pass by value

- Status: accepted
- Date: 2026-12-02
- Changes: SPEC.md sections 14, 16, 17, 18 and 23; `compiler/src/cimport.rs`, the checker, the
  C generator and `compiler/src/runtime.h`; the commit that adds this record

## Context

The user interface work after 1.0 ([0007](0007-user-interfaces-after-1.0.md)) starts with a
renderer on Metal and AppKit, then UIKit, then Android through the NDK and JNI. Every one of
those APIs is driven by callbacks: AppKit calls a delegate, a display link calls back once a
frame on a thread of its own, JNI finds native methods by symbol, FSEvents and `dispatch` take
a function pointer and a `void *` context. And their data crosses by value: `CGRect`, `CGSize`
and `NSRange` are passed and returned as structs, not pointers.

Section 14 refused all of it:

- `@export fn` was specified as `[later]` and refused with E0900, so C had no way to call Uni.
- A header name whose type held a function pointer was E0603, so `qsort`, `pthread_create`,
  `atexit` and every callback API could not even be called.
- A C struct by value was E0606: `CGRectMake` could not be called, and neither could `div`.
- An `extern fn` took only numbers, `bool` and pointers (E0605), so the Objective-C runtime's
  functions, whose headers Uni will not read, could not take a `CGRect` either.

## Decision

**`@export fn`.** `@export` gives a function declared at the top level of a file the C symbol
of its name; `@export("symbol")` gives it another, which JNI needs (`Java_com_example_App_onDraw`
is not a Uni name). Its parameters and result are what an `extern fn` takes, by value, and it is
not generic, `async` or a method and returns no view (E0605). The symbol is a C identifier, not
`main` and not starting with `uni_` or `fn_`, which the generated C uses (E0006), and no two
functions export one symbol (E0112). In C, the symbol is a small function with C's
conventions that calls the Uni function: Uni passes a read-only struct larger than 16 bytes by
pointer, C passes it by value, and the small function bridges them. It is declared under a name
of its own and bound to the symbol with an assembler label, the way an `extern fn` already was,
so a header that declares the symbol with C's spelling of the types (`const char *` where Uni
has `*u8`, `long` where Uni has `int64_t`) never clashes with it. C may call every exported
function, so each is generated even when no Uni code calls it.

An exported function is synchronous: C calls it and waits. It cannot be `async`; it may `spawn`
work and collect it with `task.wait()`, and it is `@blocking` if it blocks, as any function
is. It never reaches the event loop, which only async code can. A panic in it ends the program
with status 101, as every panic does. Nothing unwinds through C's frames, so there is no
question of what C's code in between does about it.

**C function pointers.** `extern fn(A, B): R` is the type of a pointer to a C function: one
word, nullable, compared and printed like a raw pointer. A header's function pointer types, in
parameters, variables, struct fields and typedefs, now map to it, with `const` dropped as
everywhere else. Where one is expected, a function's name becomes one, and so does a closure
literal that captures nothing; a header function named without a call (`c.free`) is one too.
Calling one needs `unsafe` (E0601), as calling any C function does.

A closure that captures cannot be a C function pointer, and neither can a `fn` value in a
variable, which may hold captured data (E0607): a C function pointer is a bare address that C
calls with only its own arguments. Callbacks get their data the way C APIs already provide, a
`*void` user-data argument that C hands back. The pattern is in section 14: a pointer to the
data (`&totals` while the call runs, `alloc` for data C keeps), turned back with `as` in a
function that captures nothing, and for a closure, a struct holding the closure, called by one
function that serves every closure. Giving it back takes one new rule, also in section 14:
`p.*` passed to an `own` parameter moves the value out of the memory, so a release callback
can drop the closure and what it captured, then `free` the memory.

**C structs by value.** A struct or union the headers define is a plain value: passed to and
returned from C by value, kept in variables, fields and lists, copied by assignment, its fields
read and written (nested, and through a pointer in `unsafe`), made with
`c.CGRect { origin: o, size: s }` (missing fields are zero, as in C), and printed as a Uni
struct is. It has no `==`, which C does not have either (E0104). A struct the headers only
declare stays behind a pointer (E0606). The header reader already parsed clang's AST dump; it
now also takes every record definition and its fields from it, names each record by a typedef
of it where there is one (one named as its tag first, then one without a leading underscore)
so that `c.FILE` and a field of type `struct _IO_FILE *` are one type, and leaves fields it
cannot reach (bit-fields, arrays) out with their reason, for E0603 where they are used.

**`extern struct`.** For C structs whose headers Uni cannot read, above all Objective-C's,
`extern struct Name { ... }` declares one: its fields in the order written, holding what C can
hold (the types an `extern fn` takes, and fixed arrays of them), with no generics, `drop` or
`copy` (E0605). Uni structs were already laid out in the order of their fields, so the change is
the guarantee and the check, not a new layout. In every other way it is a Uni struct, with
defaults, methods and literals.

**Threads Uni did not start.** A display link or a file watcher calls back on its own thread.
There a Uni function is ordinary synchronous code, the same as on a worker thread: it may
allocate, print, call `@blocking` functions, `spawn` and `wait()`, and use `Mutex`, `RwLock`,
`Atomic` and `Channel`, which is how such a callback hands work to the rest of the program. The
runtime's thread-local state (the random number generator's seed, the locks a thread holds, the
read buffer, whether a thread is a worker) is all valid when zero, and set up when first used,
so a thread's first call needs no setup step. Two places assumed that any thread that was not
a worker was the main thread, and now ask instead: a panic jumps back to the test that is
running only on the test's own thread (elsewhere the jump would land on another thread's stack,
so it ends the program), and only the main thread collects finished `spawn` jobs. What a
callback reaches through user data must be safe for threads; a `shared` handle's count is atomic
only where the compiler sees it cross threads, so a `shared` value reached through a pointer is
not copied or dropped there. Callbacks must not come after `main` returns.

## Alternatives

- **`@repr(c) struct`.** Rust's spelling. Uni's attributes take numbers and strings, so it would
  be `@repr("c")`, and an attribute that changes what a type may hold is easy to miss in a
  review. `extern struct` reads like `extern fn`, which already means "declared by hand, the way
  C has it".
- **Allowing any plain struct by value.** Uni structs happen to have C's layout today, but making
  every struct's layout a promise would stop the compiler from ever reordering fields, and would
  let a struct with an `i64` meant as a Uni value cross into C by accident.
- **Trampolines that make capturing closures into C function pointers**, as libffi closures or
  GCC's nested functions do. They need executable memory written at run time, which iOS forbids
  and macOS hardens against, and a lifetime nobody can see. The user-data argument every C
  callback API already has does the same job safely.
- **A safe generic helper for the user data**, such as `Box.into_raw` and `Box.from_raw`, or a
  `c.context(value)` that hands back a typed `*void`. Getting the value back is still a cast from
  `*void` to a type the compiler cannot check, so it would be `unsafe` anyway, and with
  `alloc`, `p.*` and the new move out of a pointer the pattern is already short. It can be added
  later without breaking anything.
- **Unwinding a panic out of an exported function into C**, or catching it and returning a
  default. C's frames cannot be unwound portably, and a made-up return value hides the bug.
  Ending the program is what a panic already does everywhere else.
- **Setting up per-thread state on each entry from C** with a call at the start of every
  exported function. Nothing in the runtime needs it, since its thread-local state starts valid
  at zero, and a call on every entry would cost callbacks that run once a frame.
- **Reading function pointer types with `const`.** Keeping C's qualifiers would need a `const`
  pointer type in Uni for no other purpose. Uni drops `const` everywhere, and a function pointer
  passed to a header's function goes through `void *`, which C converts to any function pointer.

## Consequences

C code can call Uni, and Uni can call any C API built on callbacks or on structs passed by
value: `qsort`, `pthread_create`, event libraries with user data, Core Graphics' geometry, and
the Objective-C runtime through `extern fn` and `extern struct`. The tests in
`compiler/tests/programs/c_*.uni` cover each, with small C libraries in headers beside them, and
run clean under AddressSanitizer and UBSan with gcc and clang (and the threaded one under
ThreadSanitizer).

A function used as a C function pointer, or exported, costs one direct call from the small C
function to the Uni one, which the C compiler may inline. The benchmark kernels use none of it,
and the C they get is unchanged.

Two old faults went with this work, because the user-data pattern needs owned values behind
raw pointers: assigning to `p.*` copied the value and dropped the original, so the memory held
freed data, and reading an owned field through a pointer (`p.run`) copied the whole struct into
a temporary and dropped it. Both now treat memory behind a pointer as a place, as the
specification always said.

E0606 now means a struct the headers only declare; programs that used a defined C struct by
value, refused before, now compile. A header that declares a struct with a bit-field or an
array field can still be used, but those fields cannot be reached yet.

C calls a function through a pointer of the exact type it was declared with, or the behaviour
is undefined, and clang's UBSan checks it (`-fsanitize=function`): `void (*)(const char *)` is
not `void (*)(uint8_t *)`. So a Uni function given directly to a header's function is passed as
a small C function of exactly the header's type, `const`s and `char`s included, which converts
each argument to Uni's type and calls the Uni function. A C function pointer kept in a variable
or a struct field, or given to an `extern fn`, has Uni's spelling of the type, and is passed to a
header's function through `void *`; C code that calls it with other parameter types is what C
calls undefined, though every ABI Uni targets passes the two the same way.
