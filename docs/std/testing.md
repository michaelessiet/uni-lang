# `testing`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written `@experimental import
> testing` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

What only `test` blocks need (SPEC.md section 20). Built into the compiler.

```uni
import process
@experimental import testing

@blocking
fn git(args: [str]): String {
    return process.output_blocking("git", args) ?? testing.skip("git isn't installed")
}

test "git says its version" {
    assert git(["--version"]).starts_with("git version")
}
```

| Function | Does |
|---|---|
| `testing.skip(why: str)` | Ends the test that calls it, there or in a function it calls. `uni test` shows it as `skipped`, with `why`, and does not count it as passed |

Use it where a test would otherwise `return` early: when a program, a service or a file it needs
isn't there. A `return` there counts as a pass, though nothing was checked. For a test of code that
only some systems have, write `@target(macos)` above it instead: elsewhere it is skipped without
being built.

It ends the test at once, as a failed `assert` does, so a `defer` before it does not run. Outside a
test, and on a thread the test started, it is a panic.
