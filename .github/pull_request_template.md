**What this changes, and why**

**How it is tested**

<!-- A new example, regression program or error test (see CONTRIBUTING.md). -->

- [ ] `cargo test --release` passes in `compiler/`
- [ ] `uni fmt --check` passes on the `.uni` files touched
- [ ] SPEC.md, `compiler/README.md` and `docs/` match the change
- [ ] For code generation or the runtime: the examples it touches run clean under the sanitizers, and `python3 bench/run.py` still passes
- [ ] CHANGELOG.md says what people writing Uni will notice, breaking changes first
