# `path`

Paths as text, POSIX style with `/`: joining, normalizing, the parts of a path, relative
paths, glob patterns, and walking a directory tree. Written in Uni
([`compiler/std/path.uni`](../../compiler/std/path.uni)).

The functions that only look at text never touch the disk. `absolute`, `walk` and `glob` do.

```uni
import path

fn main(): Result<void> {
    const p = path.join("/srv/www", "css/../img/logo.png")
    print(p)
    print(path.normalize(p))
    print("{path.dir(p)} | {path.base(p)} | {path.stem(p)} | {path.ext(p)}")
    print(path.with_ext("notes.md", "html"))
    print(path.relative("/srv/www", "/srv/logs/a.log")?)
    print(path.parts("/usr//lib/./x"))
    print(path.within("/srv/www", "../etc/passwd").is_error())
    print(path.matches("src/**/*.uni", "src/a/b/main.uni"))
}
```

```
/srv/www/css/../img/logo.png
/srv/www/img/logo.png
/srv/www/css/../img | logo.png | logo | .png
notes.html
../logs/a.log
["/", "usr", "lib", "x"]
true
true
```

## Functions

| Function | Gives |
|---|---|
| `path.join(a, b): String` | `b` after `a` with one `/` between; an absolute `b` is the result, as in a shell |
| `path.join_all(parts): String` | Every part joined in order |
| `path.within(root, rel): Result<String>` | `rel` inside `root`, normalized; an error if it is absolute or climbs out with `..`. For paths that come from outside, as from a URL |
| `path.normalize(p): String` | Without repeated `/`, `.` parts, and `..` after a part; `.` for an empty path |
| `path.is_absolute(p): bool` | Whether it starts with `/` |
| `path.base(p): str` | The last part: `b.txt` for `a/b.txt` |
| `path.dir(p): str` | Everything before it: `a`; `.` when there is nothing |
| `path.ext(p): str` | The extension with its dot, `.gz` for `a.tar.gz`; empty for none or `.profile` |
| `path.stem(p): str` | The last part without its extension |
| `path.with_ext(p, ext): String` | The extension replaced, or taken away when `ext` is empty |
| `path.parts(p): List<String>` | The parts, with `/` first for an absolute path |
| `path.relative(from, to): Result<String>` | The path from the directory `from` to `to` |
| `path.absolute(p): Result<String>` | From the root, normalized, a relative path taken from the current directory |
| `path.expand_home(p): Result<String>` | `p` with a leading `~` or `~/` replaced by the user's home folder, for a path a person typed; any other path as it is, `~name` too |
| `path.matches(pattern, name): bool` | Whether a glob matches the whole of `name` |
| `path.glob(pattern): Result<List<String>>` | The paths that match, sorted. `@blocking` |
| `path.walk(root, max_depth = -1): Result<List<Entry>>` | Everything below a directory, depth first and sorted. `@blocking` |

Everything works on text alone, so `a/link/..` normalizes to `a` even when `link` is a symbolic
link to somewhere else.

## Globs

`*` stands for any run of characters other than `/`, `?` for one, `[abc]`, `[a-z]` and `[!a-z]`
for one in or not in a set, and `**` as a whole part for any number of directories, none
included. `\` takes the next character as itself. A name that starts with `.` is only matched by
a pattern part that starts with `.`, as in a shell, and `**` does not go into such directories.
`glob` reads only the directories a pattern can reach, and never follows symbolic links for
`**`.

## Walking

`walk` gives an `Entry` for each name below `root`: its `path` (`root` joined with the names),
its `kind` (a [`file.Kind`](file.md)) and its `depth` (0 for the root's own entries). Each
directory comes before what it holds. Symbolic links are listed as `Symlink` and not followed,
so a link that points up the tree cannot make it loop.

## Errors

`relative` fails when one path is absolute and the other is not, or when `from` climbs out
with `..` further than `to`. `within` fails with `the path "../etc" leaves "/srv/www"`.
`walk` and `glob` give the errors of [`fs.list_dir`](fs.md).
