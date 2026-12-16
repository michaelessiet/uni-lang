# WASI stand-ins for the playground

The playground compiles Uni's generated C for `wasm32-wasip1` with Clang running in the
browser. WASI preview 1 has no processes, pipes, signals or sockets, and Uni's runtime refers
to them whenever a program imports a standard library module. These headers let that C
compile: each missing call fails the way it would on a system that is out of the resource
(`ENOSYS`, `ECHILD`, `EAI_FAIL`), so a program that does not need them runs, and one that does
gets an ordinary error instead of a compile failure.

- `uni-wasi.h` is passed with `-include` before the program: signals, processes, sockets, pipes,
  `dlopen` and `flock` stand-ins, and working `mkstemp`/`mkdtemp` (WASI libc has none).
- `spawn.h`, `sys/wait.h` and `netdb.h` stand in for headers WASI does not have (`-I wasi`).

They are used by `src/scripts/uni-worker.js` (in the browser) and `scripts/lib/wasm-toolchain.mjs`
(when the site is built). `npm run playground` copies them to `public/playground/wasi/`.
