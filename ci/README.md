# Local CI

GitHub does not run tests for this repository. Every pull request is checked on the
author's machine before it is opened, and the results go in its description, under
**Local CI** (see `.github/pull_request_template.md`).

The workflows in this folder are the checks, written as GitHub Actions workflows so that
[`act`](https://github.com/nektos/act) runs them in Docker exactly as a runner would. They are
kept out of `.github/workflows/` so that GitHub does not run them. `.github/workflows/release.yml`
is still there: it builds the release archives when a tag is pushed, and runs no tests.

| File | Jobs |
|---|---|
| `ci.yml` | `compiler`: the test suite with its tools, databases and test data, the compile-time guard, the load smoke test, and both fuzzers for a short run. `editors`: every editor's and highlighter's tests |
| `fuzz-nightly.yml` | Both fuzzers for half an hour each, from new seeds |

## Before a pull request

On Linux, or on macOS with Docker:

```
act pull_request -W ci/ci.yml                                   # both jobs, Linux
act pull_request -W ci/ci.yml -j editors                        # one job
act pull_request -W ci/ci.yml --artifact-server-path /tmp/act   # keep what the fuzzers find
```

`compiler` runs on macOS too. `act` cannot run a macOS job, so on a Mac run its test step
natively:

```
cd compiler && cargo test --release --no-fail-fast
```

Without Docker, the same steps can be run by hand: each step in `ci.yml` is a shell command,
with the packages it needs named in the step before it.

For changes to the fuzzers, the generator or the standard library's parsers, also run the longer
fuzzing:

```
act workflow_dispatch -W ci/fuzz-nightly.yml --input minutes=30
```

## What to report

Under **Local CI** in the pull request, list each job you ran, where (macOS natively, Linux
through `act`, and the architecture), how long it took, and whether it passed. For each
failure, say whether it also fails on `main` on the same machine, and why. A job you could not
run is listed too, with the reason.

Known failures of the environment, not of the code:

- `tests/debug.rs` under `act` on an Apple Silicon Mac: gdb and lldb cannot trace an x86
  program under Rosetta. Run it in an arm64 container with ptrace allowed instead.
- `sanitized_programs` for the GPU programs (`ui_gpu`, `ui_render`, `ui_palette`,
  `ui_gallery`) under x86 emulation: ASan crashes inside lavapipe's JIT.
- The `Sublime syntax` step under x86 emulation: `bat --list-languages` prints nothing.
