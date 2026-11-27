---
name: Bug report
about: The compiler, a tool or the standard library does something wrong
labels: bug
---

**What happened**

<!-- What you ran, and what it printed. Paste the full output, errors included. -->

**What you expected**

**The smallest program that shows it**

```uni
fn main() {
}
```

```
uni run bug.uni
```

**Where**

- `uni --version`:
- OS and architecture (`uname -sm`):
- C compiler (`cc --version`, or `UNI_CC`):

<!-- "internal error: the generated C did not compile" is always a compiler bug. Attach the
C file it kept, or the output of `uni build bug.uni --emit-c -o -`. -->
