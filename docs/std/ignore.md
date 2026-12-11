# `ignore`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import ignore` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Ignore rules as git writes them, in `.gitignore` files, and walking a directory tree without
what they leave out, as git, ripgrep and file finders do. Written in Uni
([`compiler/std/ignore.uni`](../../compiler/std/ignore.uni)).

```uni
@experimental import ignore

fn main(): Result<void> {
    const r = ignore.rules("build/\n*.log\n!keep.log\n")
    print(r.verdict("logs/a.log", false))       // ignored
    print(r.verdict("keep.log", false))         // kept
    print(r.is_ignored("build/out/x.o", false)) // true: its directory is ignored

    for e in ignore.walk(".")? {
        print("{e.rel} {e.kind} {e.size}")
    }
}
```

## Rules

`ignore.rules(text)` reads the text of one ignore file into `Rules`. Its syntax is git's:

| Line | Means |
|---|---|
| `# text`, a blank line | Nothing |
| `name`, `*.log` | Without a `/` before its end: a name at any depth below the file's directory |
| `/name`, `docs/*.md` | With a `/` at its start or in its middle: a path from the file's directory |
| `name/` | Directories only |
| `!pattern` | Keeps what an earlier pattern left out |
| `**/name`, `dir/**`, `a/**/b` | `**` is any number of directories: `dir/**` is everything inside `dir` |

`*` is any run of characters but `/`, `?` one character, `[a-z]` and `[!a-z]` one in or not in
a set, and `\` takes the next character as itself (`\#`, `\!`, `\ `). Trailing spaces are dropped
unless written `\ `. Unlike a shell glob, `*` also matches names that start with `.`. Matching
a path takes at most its length times the pattern's, however many `*` and `**` the pattern
has, so a `.gitignore` from an untrusted repository cannot make a walk hang.

| Method of `Rules` | Gives |
|---|---|
| `r.verdict(rel, is_dir): Verdict` | What the last pattern that matches `rel` (a path below the file's directory, with `/`) says: `Unmatched`, `Ignored` or `Kept`. Only `rel` itself is looked at |
| `r.is_ignored(rel, is_dir): bool` | Whether `rel` or a directory above it is `Ignored`; git never looks inside an ignored directory, so nothing below one can be kept |
| `r.len()` | How many patterns there are |

## Walking

`ignore.walk(root, options)` lists everything below `root` as [`path.walk`](path.md) does,
depth first, each directory before what it holds, names in sorted order and symbolic links
listed but not followed, leaving out what these say to leave out:

| Source | Read when | |
|---|---|---|
| `Options.exclude` | Always | Patterns matched from `root`, before every file |
| `.ignore` in each directory | `ignore_files` | Wins over `.gitignore` |
| `.gitignore` in each directory, and in the directories above `root` up to its repository's top | `git_ignore` (and `parents` for those above) | |
| `.git/info/exclude` of the repository | `git_exclude` | |
| The global file: `core.excludesFile` from `~/.gitconfig` or `$XDG_CONFIG_HOME/git/config`, else `$XDG_CONFIG_HOME/git/ignore` | `git_global` | |

With `require_git` (the default) the git files count only when `root` is in a git repository,
as git's own do. A deeper directory's file wins over a shallower one's, and within a file the
last pattern that matches wins. A directory that is ignored is not entered. Names that start
with `.` are left out unless `hidden` is true or a `!` pattern keeps them, and the repository's
own `.git` directory is never listed.

`Options` has the fields `hidden` (default `false`), `git_ignore`, `git_exclude`, `git_global`,
`ignore_files`, `require_git` and `parents` (all `true`), `exclude` (`[]`) and `max_depth` (`-1`
for no limit, 0 for the root's own entries).

An `Entry` has `path` (the root joined with the names below it), `rel` (the path below the root,
with `/`), `kind` (a [`file.Kind`](file.md)), `size`, `modified_ms` and `depth`.

`ignore.repository_root(dir)` is the top directory of the git repository holding `dir` (the
nearest one up with `.git` in it), or `None`.

## Errors

`walk` fails as [`fs.list_dir`](fs.md) does when `root` cannot be read; a directory below it
that cannot be read is left out, as is an ignore file that cannot. Patterns cannot fail: one
that cannot match anything matches nothing.
