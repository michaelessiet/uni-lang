# `fs`

Files and directories, on POSIX. Built into the compiler. Paths are `str`, relative to the
current directory unless they start with `/`.

```uni
import fs
import os

fn main(): Result<void> {
    const dir = "{os.env("TMPDIR") ?? "/tmp"}/uni-fs-example"
    fs.create_dir("{dir}/notes")?
    defer fs.remove(dir) ?? print("could not remove {dir}")
    defer fs.remove("{dir}/notes") ?? print("could not remove the folder")

    const path = "{dir}/notes/todo.txt"
    fs.write_text(path, "milk\n")?
    fs.append_text(path, "bread\n")?
    defer fs.remove(path) ?? print("could not remove {path}")

    for line in fs.read_text(path)?.lines() {
        print("- {line}")
    }
    print(fs.list_dir("{dir}/notes")?)
    print("{fs.exists(path)} {fs.is_dir(path)} {fs.read_bytes(path)?.len} bytes")

    match fs.read_text("{dir}/missing.txt") {
        Ok(_) => print("unexpected")
        Err(e) => print(e.message.starts_with("cannot read"))
    }
}
```

```
- milk
- bread
["todo.txt"]
true false 11 bytes
true
```

`defer` runs in reverse order, so the file goes first, then the folders.

## Replacing a file

`write_text` and `write_bytes` write a new file in the same folder (named `.<name>.<random>.tmp`)
and rename it over the old one, which a reader sees change all at once. The new file keeps the
old one's permissions and owner, and a symbolic link is followed: the file it points to is
replaced, and the link stays. A file that cannot be replaced so is written in place, as
`file.create` would: one with more than one name (hard links), where every name must see the
change; one whose owner this program cannot give the new file; something that is not a regular
file, such as `/dev/null` or a named pipe; and a file in a folder where no new file can be made.
A program watching the folder ([`watch`](watch.md)) sees a replaced file as created, not
modified. Extended attributes and access control lists of the old file are not carried over.

## Functions

| Function | Does |
|---|---|
| `fs.read_text(path): Result<String>` | The whole file as text; an error if it is not valid UTF-8 |
| `fs.read_bytes(path): Result<List<u8>>` | The whole file as bytes |
| `fs.write_text(path, text): Result<void>` | Writes the file, replacing what was there. The text goes to a new file beside it, renamed over the old one once written, so the file is never seen half written and a failed write leaves the old one as it was |
| `fs.write_bytes(path, bytes: [u8]): Result<void>` | The same, with bytes |
| `fs.append_text(path, text): Result<void>` | Adds to the end of the file, creating it if missing |
| `fs.exists(path): bool` | Whether anything is there |
| `fs.is_dir(path): bool` | Whether it is a directory |
| `fs.list_dir(path): Result<List<String>>` | The names in a directory, sorted, without `.` and `..`. A name that is not UTF-8 has U+FFFD in place of what is not |
| `fs.create_dir(path): Result<void>` | Creates a directory and any missing parents; an existing one is fine. The empty path is an error |
| `fs.remove(path): Result<void>` | Removes a file or an empty directory |
| `fs.rename(from, to): Result<void>` | Renames or moves, replacing `to` if it is a file |

## Blocking

Every function here is `@blocking`. Mark a function that calls one `@blocking` (the
compiler offers the fix), and keep them out of async functions: there, run the work in
`spawn(() => ...)`, whose closures may block, and `await` the task.

## Errors

The message says what failed, on which path, and why, with the operating system's reason:

```
cannot read "notes.txt": No such file or directory
cannot read "photo.jpg" as text: it is not valid UTF-8
cannot write "out/report.txt": No such file or directory
cannot list "src": Not a directory
cannot create the directory "notes.txt": File exists
cannot remove "build": Directory not empty
cannot rename "a.txt": No such file or directory
cannot write "upload.sh\0.png": the path holds a zero byte
```

A path with a zero byte in it is refused, since the system would take it only up to that byte;
`exists` and `is_dir` answer `false` for it.

`result ?? fallback` on a `Result<void>` runs the fallback when there is an error, which
suits cleanup: `defer fs.remove(path) ?? print("not removed")`.
