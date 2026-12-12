# 0031: Text from the system is made valid, files are replaced whole, and output that cannot be written is not ignored

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 13 (`§13/os-io`, `fs`, `process`); docs/std/io.md, os.md, fs.md,
  file.md, process.md, api-guidelines.md; the runtime's files, processes and standard output;
  the commits on the branch that adds this record

## Context

Four ways in which a program met the operating system did the wrong thing quietly:

- **Text that is not UTF-8.** `io.read_line`, `io.read_all`, `process.output_blocking`,
  `fs.list_dir`, `os.args`, `os.env`, `os.cwd` and `file.read_link` copied the system's bytes
  into a `String` unchecked. A file name in Latin-1, or a byte of binary output, made a `String`
  that was not UTF-8, which every function on `String` assumes it is: `json` wrote invalid
  JSON, and `chars()` read past what it should. `uni run prog.uni $'x\377'` did not get as far
  as the program: the compiler panicked on the argument.
- **A zero byte in a path, an argument or a variable.** The text went to C cut at that byte:
  `fs.write_text("upload.sh\0.png", ...)` wrote `upload.sh`, an argument `"a\0b"` was `"a"`.
- **Writing a file in place.** `fs.write_text` truncated the file and wrote it: a reader saw it
  empty or half written, and a full disk left it empty. `file.copy(p, p)`, or a copy onto a link
  to the source, emptied the file before reading it.
- **Standard output.** A failed write to standard output was ignored: `uni run report.uni >
  /dev/full` printed nothing and exited 0. And since the runtime left `SIGPIPE` to its default,
  a write to any closed pipe ended the program, a named pipe whose reader had gone as much as
  standard output.

## Decision

**Text the system gives is made valid.** Where the system hands over bytes that are usually
UTF-8 (arguments, environment variables, the current folder, file names, link targets, standard
input, a child's output read as text), what is not UTF-8 becomes U+FFFD, as
`String.from_utf8_lossy` does. Text the program reads from a file it chose with `fs.read_text`
or `Reader.read_line` stays checked: that is an error, as before. `uni` passes the arguments
after the file of `uni run` to the program as they came.

**Text with a zero byte is refused.** A path, program, argument or environment variable with
one is an error: `cannot write "upload.sh\0.png": the path holds a zero byte`, `cannot run
"echo": an argument holds a zero byte`. `fs.exists` and `fs.is_dir` answer `false`.

**Files are replaced whole.** `fs.write_text`, `fs.write_bytes` and `file.copy` write a new
file beside the target and rename it over the target; a symbolic link is followed and stays.
The new file has the old one's owner, and its permissions (`file.copy`: the source's). What cannot be replaced so is written in
place: a file with more than one name, one whose owner cannot be given, anything that is not a
regular file. A copy onto its own source is an error, found by device and inode. Errors from
`close` are reported by `fs.write_*`, `file.copy` and `Writer.close`.

**Standard output that cannot be written is not ignored.** The runtime catches `SIGPIPE` with a
handler that does nothing, so a write to a closed pipe fails with `EPIPE` (as in Go and Rust).
For standard output that failure ends the program as the signal would have, quietly and with
status 141 in a shell (`prog | head -1`). Any other failure of standard output is kept, and at
exit the program writes `error: cannot write to standard output: <reason>` and exits with 1.
Other pipes and named pipes return `Broken pipe` from the write.

## Alternatives

- **Errors for text that is not UTF-8.** `os.args()` and `fs.list_dir` would become
  `Result`s, or would fail as a whole for one odd name. Most programs print or compare these
  names; a lossy one does both. A program that must keep such names exactly needs bytes
  functions (`os.args_bytes`, `fs.list_dir_bytes`); they can be added without changing these.
- **`OsString`, as in Rust.** A second string type for one rare case, which every user of
  `os.args()` would have to convert.
- **Ignoring `SIGPIPE` entirely.** A program printing into `head` would then see write errors
  on every later `print`, and keep running. Go and Rust end it for standard output only; so does
  this.
- **Truncating in place but checking errors.** A full disk would still leave the file empty,
  and a reader would still see it half written.

## Consequences

- A watcher sees a file written with `fs.write_text` as created, not modified, as it sees an
  editor's atomic save. A file's extended attributes and access control lists are not carried
  to the new file. Writing needs permission to make a file in the folder; where that is missing,
  the write is done in place as before.
- A program whose standard output fails exits with 1 where it exited with 0; one killed by
  `SIGPIPE` on standard output is killed as before. A `SIGPIPE` handler is installed only when
  the signal was at its default; a program started with it ignored keeps it ignored.
- Text with U+FFFD in it no longer names the file it came from: `fs.read_text` of a lossy
  name fails. That is the cost of a `String` that is always valid.
