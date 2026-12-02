# `fuzzy`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import fuzzy` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Fuzzy matching of text as it is typed against names and paths, as file finders and command
palettes do: `mn` finds `main.uni`, and a typo or two is forgiven. Written in Uni
([`compiler/std/fuzzy.uni`](../../compiler/std/fuzzy.uni)).

```uni
@experimental import fuzzy

fn main() {
    var m = fuzzy.matcher("mn")
    print(m.score("main.uni"))      // Match { score: 30, end: 2, exact: false } with typos 0
    print(m.score("readme"))        // None

    const files = [fuzzy.Item { path: "src/main.uni" }, fuzzy.Item { path: "docs/manual.md" }]
    const dirs = [fuzzy.Item { path: "src" }, fuzzy.Item { path: "docs" }]
    for h in fuzzy.find("main", files, dirs, 10).hits {
        print("{h.index} {h.is_dir} {h.score}")
    }
}
```

## Matching

`fuzzy.matcher(needle, options)` makes a `Matcher`, and `m.score(haystack)` gives a `Match` or
`None`. A matcher reuses its buffers, so `score` needs it in a `var`.

The score is that of the best alignment of the needle in the haystack, by Smith-Waterman with
affine gaps, the algorithm of fzf and of the [frizbee](https://github.com/saghen/frizbee)
library, whose scores these are, value for value (checked against frizbee 0.10 on thousands of
pairs). Matching ignores case. `Scoring` holds the points, frizbee's by default:

| Field | Default | For |
|---|---|---|
| `match_score` | 12 | Each needle character matched |
| `mismatch_penalty` | 6 | A needle character aligned with another |
| `gap_open_penalty`, `gap_extend_penalty` | 5, 1 | A gap in the alignment, and each character it goes on |
| `prefix_bonus` | 12 | Matching the haystack's first character |
| `delimiter_bonus` | 4 | Matching just after a delimiter: any ASCII byte but a letter or digit |
| `capitalization_bonus` | 4 | Matching an uppercase letter just after a lowercase one |
| `matching_case_bonus` | 4 | Matching in the needle's own case |
| `exact_match_bonus` | 8 | A haystack that is the needle, case included (16 bytes at most) |

`Options` has `max_typos`, how many needle characters may be missing from a haystack that
still matches (0 by default, -1 for any number), and `scoring`. A `Match` has `score`, `end`
(the byte offset where the alignment ends) and `exact`.

As in frizbee, gaps along the haystack are reckoned over columns of 16 bytes, so a few scores
depend on where those columns fall; and with `max_typos` 0 the alignment starts at the first
16 bytes that hold the needle's first character, which moves the prefix bonus there. A
haystack longer than 512 bytes is matched greedily, each needle character at its first place.

## Finding paths

`fuzzy.find(query, files, dirs, limit)` ranks the files and directories of a project for what
was typed, as the [fff](https://github.com/dmtrKovalenko/fff) file finder does, and gives the
best `limit` (`Found.hits`, best first) and how many matched (`Found.total`). Each `Item` has a
`path` (with `/`, a directory's without one at its end), `modified_ms` and `changed`. A `Hit`
has the `index` of its item in `files` or `dirs`, `is_dir` and `score`.

- Each word of the query must match (words of one character are left out of the matching), and
  the score is the average of the words'. Up to a quarter of the first word's length, from 2
  to 6 characters, may be missing.
- A file scores 40 % more when the first word matches its whole name, and up to a sixth more
  (at most 30) when it matches in the name; an entry point (`index.ts`, `main.rs`, `mod.rs` and
  the like) a little more when the match is elsewhere; a `changed` file 15 % more. A query
  with `/` in it scores paths that end as it does higher.
- A directory is matched as its path with `/` at the end, and scores 40 % more for its whole
  last name and a sixth more for a match in it.
- `*.ext` keeps files with that extension; `!word`, `!*.ext` and `!glob` leave paths out; a
  word with `*`, `?`, `[` or `{` keeps the paths that glob matches; `type:` and `status:` words
  are dropped. A `:12`, `:12:4`, `:3-9` or `(12)` at the end of the last word is left out.
- With no word to match, every path that passes the constraints is a hit, scored 0.
- Ties: files with the same score rank by the second they changed, newest first, then in the
  order given; directories in the order given; files before directories.

Where fff sorts with Rust's unstable sorts (more than 100 matches, or more than 20 hits merged
from files and directories), the order of hits with the same score may differ from fff's.
