# `diff`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import diff` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Unified diffs, as `git diff`, `git show`, `git format-patch` and `diff -u` write them: reading
a patch into its files, hunks and lines, and writing it back; and comparing two texts, by
lines, words or characters, into the changes and hunks git would find. Written in Uni
([`compiler/std/diff.uni`](../../compiler/std/diff.uni)).

```uni
@experimental import diff
import process

async fn main(): Result<void> {
    const out = await process.command("git", ["diff", "--find-renames", "HEAD"]).output()?
    const p = diff.patch(out.text())
    for f in p.files {
        print("{f.kind} {f.path()} +{f.additions()} -{f.deletions()}")
        for h in f.hunks {
            print("  @@ -{h.old_start},{h.old_lines} +{h.new_start},{h.new_lines} @@ {h.section}")
        }
    }
}
```

## Reading

`diff.patch(text): Patch` reads one patch. It never fails: a line it does not understand is
skipped, and a hunk cut short (by a size limit, say) keeps the lines it has. Line ends are line
feeds; a carriage return before one, in a file with CRLF line ends, stays at the end of the
line's text.

`diff.patches(text): List<Patch>` reads the output of `git format-patch --stdout` with
several commits: a patch starts at each line `From <commit> ...`. Text with no such line is one
patch.

| Type | Holds |
|---|---|
| `Patch { header, files }` | `header` is the text before the first file, such as a commit's headers and message; empty if none |
| `FileDiff { kind, old_path, new_path, old_mode, new_mode, similarity, dissimilarity, old_oid, new_oid, binary, binary_patch, git, old_prefix, new_prefix, hunks }` | One file. Paths are `None` for `/dev/null`: no old path for a file that is new, no new one for a file that was removed |
| `enum Kind { Modified, Added, Deleted, Renamed, Copied }` | What happened to the file |
| `Hunk { old_start, old_lines, new_start, new_lines, section, lines }` | `@@ -old_start,old_lines +new_start,new_lines @@ section`; a count left out is 1 |
| `Line { kind, text, newline }` | `text` is without its mark and line feed; `newline` is false for the last line of a file that does not end in one (`\ No newline at end of file`) |
| `enum LineKind { Context, Added, Removed }` | Displays as ` `, `+` and `-` |

| Method | Gives |
|---|---|
| `f.path()` | The new path, or the old one for a file that was removed |
| `p.additions()`, `p.deletions()`, and the same on `FileDiff` and `Hunk` | How many lines were added and removed |
| `h.is_complete()` | Whether the hunk has all the lines its header counts |
| `p.to_text()`, `f.to_text()`, `h.to_text()` | The text, as git writes it |

What a git patch says is read from every line git writes:

| Line | Read into |
|---|---|
| `diff --git a/x b/y` | The paths, until a line below says them for sure. Unquoted names with spaces are split where both halves name the same file, or else before the last `b/` |
| `old mode`, `new mode`, `new file mode`, `deleted file mode` | `old_mode`, `new_mode`, and `kind` `Added` or `Deleted` |
| `similarity index N%`, `dissimilarity index N%` | `similarity`, `dissimilarity` |
| `rename from`, `rename to`, `copy from`, `copy to` | The paths, and `kind` `Renamed` or `Copied` (`git diff -M`, `-C`) |
| `index abc..def 100644` | `old_oid`, `new_oid`, and the mode when it did not change |
| `Binary files a/x and b/x differ` | `binary` |
| `GIT binary patch` and its `literal` or `delta` blocks | `binary`, and the blocks as written in `binary_patch` (`git diff --binary`) |
| `--- a/x`, `+++ b/x` | The paths; `/dev/null` is no path |
| `@@ -a,b +c,d @@ section` and the lines after it | A hunk |
| `\ No newline at end of file`, or any line starting with `\` | The line before it has `newline` false |

Paths that git quotes, those with a quote, a backslash, a control character or a byte above
127 (`core.quotePath`), are read back to their text: `"t\303\251st.txt"` is `tést.txt`.
`diff.unquote(text)` does that for one path, and `diff.quote_path(prefix, path)` writes one as
git does. git's `a/` and `b/` are taken off the paths and kept in `old_prefix` and
`new_prefix`, as are the `c/`, `i/`, `w/` and `o/` of `diff.mnemonicPrefix`.

A `diff --git` line starts a file only when a line of git's extended header or a `---` line
follows it, as git always writes, so a commit message with such a line stays in the header.
A patch that is not git's is a run of files, each a `---` line, a `+++` line and hunks; a time
after a tab on those lines is left out of the path, and the paths are kept as written.

## Writing

`Patch.to_text()` writes a patch back as git writes it, so that the text of `git diff` (with
any of the options above) reads and writes back to the same text. A file that came from a
patch that is not git's is written as `diff -u` writes it, without the times. What follows the
last file of a patch, such as the version `git format-patch` writes after `-- `, is not kept.
A hunk cut short is written with the counts of the lines it has.

## Comparing

`diff.compare(old, new, path)` compares two texts and gives the `FileDiff` that `git diff`
would write for them, so `to_text()` on it is git's patch. `diff.hunks(old, new)` gives the
hunks alone. The changes are the shortest edit, found by Myers' algorithm in linear space after
the start and end the texts share are set aside.

```uni
@experimental import diff

fn main() {
    const saved = "fn total(prices) \{\n    sum(prices)\n\}\n"
    const buffer = "fn total(prices, tax) \{\n    sum(prices) + tax\n\}\n"
    print(diff.compare(saved, buffer, "total.uni").to_text())
    for c in diff.line_changes(saved, buffer) {
        print("lines {c.old_start}..{c.old_end} became {c.new_start}..{c.new_end}")
    }
}
```

| Function | Gives |
|---|---|
| `compare(old, new, path, old_path: None, context: 3, added: false, deleted: false)` | A git `FileDiff`: `Modified`, or `Renamed` with `old_path`, `Added` or `Deleted` with `added` or `deleted` |
| `hunks(old, new, context: 3)` | Hunks with up to `context` lines around each change; changes closer than twice that share a hunk, as `diff -u` and git make them |
| `line_changes(old, new)` | The changed lines, for a diff gutter: each `Change` says which lines of `old` (`old_start` to `old_end`, counted from 0) became which of `new` |
| `word_changes(old, new)`, `char_changes(old, new)` | What changed inside a line, as byte offsets: a word is a run of letters, digits and `_` (and any character past ASCII), a run of spaces, or one other character |
| `changes(old, new)` | The changes between two lists of numbers, for anything else to compare |

`Change { old_start, old_end, new_start, new_end }` is one replaced run; `is_insertion()` when
it takes nothing of `old`, `is_deletion()` when it takes nothing of `new`. Changes come in
order and never touch.

Lines are compared without their line end, so a CRLF text and an LF one compare alike, but a
last line without a line feed differs from the same line with one, and is written with
`\ No newline at end of file`. Where an inserted or deleted run could go in more than one place
(a run of `}` lines, say), it is put where git puts it: as low as it goes, or else where its
last line is blank. On the texts in the tests, `compare` writes what `git diff --no-index` does.

## Not yet

- Combined diffs (`diff --cc`, `diff --combined`, from merges) are read as text, not files.
- Applying a patch is not here yet.
- Only Myers' diff, always the shortest edit: no patience or histogram diff, and no cut-off,
  so two large texts with little in common take time that grows with their size times the
  size of the edit.

## Testing

- [`compiler/tests/programs/std_diff.uni`](../../compiler/tests/programs/std_diff.uni) reads
  real `git diff` output: changes with function context, renames and copies, mode changes and
  a symbolic link, files without a last line feed, added, removed and empty files, binary files
  with and without `--binary`, quoted paths, mnemonic prefixes, `--no-index`, CRLF lines, a
  `git format-patch` series, `diff -u`, and patches cut short. Each git patch writes back to
  its text. It also runs under AddressSanitizer and UBSan.
- [`compiler/tests/programs/std_diff_compare.uni`](../../compiler/tests/programs/std_diff_compare.uni)
  compares texts the way an editor's git gutter does: added, deleted and changed lines against
  the saved file, the words that changed inside a line, the patch, and a 20,000-line file. The
  module's own tests check that each edit applied gives the new text (200 random pairs), that
  the edit is the shortest, and that hunks and slid changes match `git diff`.
- **Fuzzing.** `diff` is a target of `uni-fuzz parsers`
  ([`compiler/fuzz/targets/diff.uni`](../../compiler/fuzz/targets/diff.uni)), seeded with the
  same patches: it reads any text, checks that what it reads is UTF-8 and that no hunk holds
  more lines than it counts, and that the text it writes reads back to a patch that writes the
  same text again.
