**What this changes, and why**

**How it is tested**

<!-- A new example, regression program or error test (see CONTRIBUTING.md). -->

**Local CI**

<!-- GitHub runs no tests: run CI yourself before opening this (ci/README.md). For each job
     (compiler on macOS, compiler and editors on Linux through act), say where it ran, how long
     it took and whether it passed. Explain each failure, and whether it also fails on main. -->

- [ ] CI passes locally (`ci/README.md`), with the results above
- [ ] `uni fmt --check` passes on the `.uni` files touched
- [ ] SPEC.md, `compiler/README.md` and `docs/` match the change
- [ ] For code generation or the runtime: the examples it touches run clean under the sanitizers, and `python3 bench/run.py` still passes
