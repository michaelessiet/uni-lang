# `file`

Files held open: reading and writing a piece at a time, buffered lines, seeking and locks.
Also the details of a path, symbolic links, permissions, temporary files and directories,
copying, and removing a whole tree. Written in Uni
([`compiler/std/file.uni`](../../compiler/std/file.uni)).

[`fs`](fs.md) reads and writes whole files at once. Use `file` for files too large to hold in
memory, logs written as a program runs, lock files, and the rest below.

```uni
import file

fn main(): Result<void> {
    const dir = file.temp_dir()?
    defer file.remove_all(dir) ?? print("could not remove {dir}")
    const path = "{dir}/access.log"

    var w = file.writer(file.append(path)?)
    for i in 1..=3 {
        w.write_line("request {i}")?
    }
    w.close()?

    var r = file.reader(file.open(path)?)
    while const line = r.read_line()? {
        print(line)
    }

    const info = file.info(path)?
    print("{info.kind}, {info.size} bytes, mode {info.mode}")

    const lock = file.open_with("{dir}/app.lock", file.Options { write: true, create: true })?
    print("locked: {lock.try_lock()?}")
}
```

```
request 1
request 2
request 3
file, 30 bytes, mode 420
locked: true
```

## Opening files

| Function | Gives |
|---|---|
| `file.open(path): Result<File>` | The file, for reading |
| `file.create(path): Result<File>` | The file, for writing; made if missing, emptied if not |
| `file.append(path): Result<File>` | The file, for writing at its end; made if missing |
| `file.open_with(path, options): Result<File>` | The file, opened as an `Options` says |

`Options` has the fields `read` (default `true`), `write`, `append`, `create`, `truncate`,
`create_new` (make the file, and fail if it is there: the way to take a lock file) and `mode`
(permission bits for a new file, default 420, which is `0644`).

## `File`

A `File` closes when it is dropped, or with `close()`. It moves and is not copied.

| Method | Does |
|---|---|
| `f.read(max = 65536): Result<List<u8>>` | Up to `max` bytes; an empty list at the end |
| `f.read_all(): Result<List<u8>>`, `f.read_text(): Result<String>` | The rest of the file |
| `f.write(text)`, `f.write_bytes(data)` | Writes all of it; `Result<void>` |
| `f.seek(offset, from = Seek.Start): Result<i64>` | Moves the position; `Seek` is `Start`, `Current` or `End`. Gives the new position |
| `f.position(): Result<i64>` | The position from the start |
| `f.set_len(size)` | Cuts or extends the file |
| `f.sync()` | Waits until what was written is on the disk |
| `f.info(): Result<Info>` | The file's details |
| `f.lock(exclusive = true)`, `f.try_lock(exclusive = true): Result<bool>`, `f.unlock()` | An advisory lock (`flock`); `try_lock` does not wait |
| `f.path` | The path it was opened with |

## Buffers

`file.reader(f, size = 65536)` gives a `Reader` and `file.writer(f, size = 65536)` a `Writer`;
each takes the file.

| `Reader` | |
|---|---|
| `r.read_line(): Result<String?>` | The next line without `\n` or `\r\n`; `None` at the end. An error if it is not UTF-8 |
| `r.read_line_bytes(): Result<List<u8>?>` | The same, as bytes |
| `r.read_until(byte): Result<List<u8>?>` | Up to and including the byte |
| `r.read(max)`, `r.read_text()` | Bytes, or the rest as text |
| `r.into_file(): File` | The file back |

| `Writer` | |
|---|---|
| `w.write(text)`, `w.write_line(text)`, `w.write_bytes(data)` | Adds to the buffer, writing it out when full |
| `w.flush()` | Writes the buffer out |
| `w.close()` | Flushes and closes the file. An error writing out the buffer, or one the system reports only on closing (a full disk on some network file systems), is returned |
| `w.into_file(): Result<File>` | Flushes and gives the file back |

A `Writer` that is dropped without `flush` or `close` loses what its buffer holds.

## Paths

| Function | Does |
|---|---|
| `file.info(path): Result<Info>` | The details, following symbolic links |
| `file.link_info(path): Result<Info>` | The details of a link itself |
| `file.set_mode(path, mode)` | Changes the permission bits |
| `file.write_text(path, text, mode)`, `file.write_bytes(path, data, mode)` | The whole file, replaced as [`fs.write_text`](fs.md#replacing-a-file) does, with `mode` as its permission bits from the start: 384 (`0600`) for a token or a key |
| `file.symlink(target, link)`, `file.read_link(path): Result<String>` | Makes or reads a symbolic link. A target that is not UTF-8 is read with U+FFFD in place of what is not |
| `file.real_path(path): Result<String>` | The absolute path with every symbolic link, `.` and `..` resolved (`realpath`); an error if it or a directory on the way is missing |
| `file.copy(from, to): Result<i64>` | Copies contents and permission bits; gives the bytes copied. The copy replaces `to` as [`fs.write_bytes`](fs.md#replacing-a-file) does, so `to` is never seen half copied. An error, with nothing changed, when `to` is `from` itself or a link to it |
| `file.remove_all(path)` | Removes a file or a whole tree, not following links, even one put in place of a folder while it runs: nothing outside the tree is removed. A missing path is not an error |
| `file.temp_dir(prefix = "uni-"): Result<String>` | Makes a new private directory in `file.temp_root()`, and gives its real path, without symbolic links: the one `os.cwd` gives in it. macOS's temporary folders are behind a link |
| `file.temp_file(prefix = "uni-"): Result<String>` | Makes a new empty private file there |
| `file.temp_root(): String` | `TMPDIR`, or else `/tmp`, or `/data/local/tmp` on Android, which has no `/tmp` |

`Info` has `kind` (`Kind.File`, `Dir`, `Symlink` or `Other`), `size`, `modified_ms` (since
1970-01-01T00:00:00Z) and `mode`, and the methods `is_file()`, `is_dir()` and `is_symlink()`.

## Classifying errors

| Function | Whether the error says |
|---|---|
| `file.is_not_found(e)` | The file or directory is not there (`ENOENT`) |
| `file.is_permission_denied(e)` | The program may not do it (`EACCES` or `EPERM`) |

They read errors of `file`, `fs` and `path` alike, which all end in the system's reason.

## Blocking and errors

Everything that touches the disk is `@blocking`; in async code, run it in `spawn`. Errors name
the operation, the path and the reason, as `cannot open "/var/log/x": Permission denied` or
`cannot read "data.bin" as text: it is not valid UTF-8`. A path with a zero byte in it is
refused, `cannot open "a\0b": the path holds a zero byte`, since the system would take it
only up to that byte. Copying a file onto itself is `cannot copy "a.txt" to "a.txt": they are
the same file`.
