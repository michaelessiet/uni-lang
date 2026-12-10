# 0022: Objective-C classes are declared in Uni and written out as Uni

- Status: accepted
- Date: 2026-12-05
- Changes: SPEC.md section 14 (`<!--§14/objc-extern-class-->` to `<!--§14/objc-other-systems-->`)
  and the grammar; `compiler/src/objc.rs`, the `__objc` intrinsic in `check.rs` and its C in
  `codegen.rs`; `std apple`; the macOS platform of `ui` (`compiler/std/ui/host.macos.uni`,
  `metal.uni`); the tests `compiler/tests/objc.rs`, `compiler/tests/objc/` and six
  `compiler/tests/errors/objc_*`; the commit that adds this record.

## Context

`ui` on macOS needs AppKit, QuartzCore and Metal, which are Objective-C: a window, a view
that takes the mouse, the keys and an input method's text, a layer to draw in, and Metal's
devices, queues and pipelines. Decision 0012 made `objc_msgSend` callable as an `extern fn`,
but each call by hand needs a cast to the exact C function type of its selector, a retain or
release that follows Cocoa's naming rules, and, for a class of one's own, a call of
`objc_allocateClassPair` and an `IMP` for each method. A wrong cast is undefined behaviour,
and a wrong retain a leak or a crash later. Section 5.3 of docs/proposals/ui.md proposed
declarations the compiler turns into that C; milestone U5 built them.

## Decision

`extern objc class Name: Super { methods }` declares a class the runtime has, and
`objc class Name: Super, Protocol... { fields and methods }` defines one, as SPEC.md section
14 says. Neither is a new kind of type in the checker. Before the program is checked,
`objc.rs` writes each one out as ordinary Uni: a struct holding one strong reference, with
`drop` releasing it and `copy` retaining it, and methods whose bodies call one intrinsic,
`__objc`, that sends a message with the exact C type of the call. The way `components.rs`
writes out components is the same. A defined class keeps its fields in a Uni struct behind
one instance variable of the object; its methods are that struct's (with `mut self`, since
the runtime may call one while another runs) and are registered under their selectors the
first time the class is used.

Results are owned whatever their family: the `alloc`, `new`, `copy`, `mutableCopy` and
`init` families give their reference to the caller, and the others are retained. An `init`
takes `own self`. A result that is not optional and comes back `nil` panics. Sending is
`unsafe`. A struct result of more than 16 bytes goes through `objc_msgSend_stret` on x86_64.

Protocols are not declared: a defined class names the protocols it conforms to, and the
runtime finds them by name. Metal's objects, which Objective-C knows only by protocols, are
declared as classes in `std apple`, without a class object.

On other systems the declarations compile, and using one traps, so `ui` and `std apple`
build everywhere.

## Alternatives

- **Calls of `objc_msgSend` by hand, wrapped in `std apple`.** Every wrapper repeats the cast
  and the ownership rule, which is where the bugs are, and classes of one's own would still
  need a page of runtime calls each.
- **A new kind of type in the checker for Objective-C objects.** Writing them out as Uni keeps
  the checker, the borrow rules and the code generator as they are; the cost is diagnostics
  phrased in terms of the written-out struct in a few places, which `objc.rs` heads off by
  checking the declarations first (E0101, E0112, E0115, E0605).
- **Generating the declarations from Apple's headers first (`uni objc-bindgen`).** The
  generator needs the declarations to generate. `std apple` is written by hand for now, with
  what `ui` uses.
- **libobjc2 on Linux, so the interop is tested there too.** It was planned; the Mac was at
  hand, so the tests run on macOS and the rest of CI checks that the declarations compile.

## Consequences

`ui.run` opens a real window on a Mac, drawn with Metal from the same shaders as Vulkan, with
the mouse, the keys and input methods. Not built yet: `extern objc protocol` with `@optional`
methods, `extern block` (Objective-C blocks), `objc.Weak<T>`, an `autoreleasepool` block (there
are `apple.push_pool` and `pop_pool`), `uni objc-bindgen`, libobjc2 on Linux, and JNI for Android.
