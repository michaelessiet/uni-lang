# `regex`: regular expressions

`import regex`

Compiles a pattern once and matches it against text. The compiled pattern runs as a Pike VM,
which follows every way the pattern could match at once, with no backtracking, so no pattern
can make one search take more than time linear in the text (see [How long matching
takes](#how-long-matching-takes)). Matches are leftmost-first, as in Perl, Python and
JavaScript: alternatives are tried in order, and greedy quantifiers prefer to take more.

Text is UTF-8. `.` and classes match whole characters; offsets are in bytes, as everywhere
else in Uni. A byte that does not start a whole character, as in text cut in the middle of
one, is read as U+FFFD on its own.

```uni
import regex

fn main(): Result<void> {
    const date = regex.compile("(?<y>\\d\{4\})-(?<m>\\d\{2\})-(?<d>\\d\{2\})")?
    const m = date.find("due 2024-03-09")!
    print(m.text())                     // 2024-03-09
    print(m.named("m"))                 // Some("03")
    print(date.replace("from 2024-03-09", "$3/$2/$1"))     // from 09/03/2024
    for word in regex.compile("\\w+")?.find_all("one two") {
        print("{word.start()}..{word.end()} {word.text()}")     // 0..3 one, then 4..7 two
    }
}
```

In a Uni string, `{` starts an interpolation, so a pattern's braces are written `\{` and
`\}`, and its backslashes `\\`: `"\\d\{2,4\}"` is the pattern `\d{2,4}`. A count left
unescaped, as in `"\\d{4}"`, would be the pattern `\d4`; the compiler warns about it
(W0001), and `uni fix` escapes the braces.

## Syntax

| Pattern | Matches |
|---|---|
| `a`, `é`, `\.`, `\*`, `\\` | The character itself; any character but a letter or digit may be escaped |
| `.` | Any character except `\n`; with the `s` flag, `\n` too |
| `[abc]`, `[a-z0-9_]`, `[^a-z]` | A character in the class, or not in it. `]` first and `-` at either end are literal |
| `\d`, `\w`, `\s` | An ASCII digit, word character (`[0-9A-Za-z_]`) or space (`[\t\n\v\f\r ]`) |
| `\D`, `\W`, `\S` | Any character that is not one of those; also inside classes: `[\d.]` |
| `\n`, `\t`, `\r`, `\f`, `\v`, `\0`, `\x41`, `\x{1F600}`, `\u{e9}` | Characters by escape or code point |
| `^`, `$` | The start or end of the text; with the `m` flag, of a line too |
| `\A`, `\z` | The start or end of the text, whatever the flags |
| `\b`, `\B` | A word boundary, or a place that is not one (ASCII words) |
| `(x)` | A capture group, numbered from 1 by its `(` |
| `(?<name>x)`, `(?P<name>x)` | A named capture group, which also has a number |
| `(?:x)` | A group that does not capture |
| `x\|y` | `x`, or else `y` |
| `x*`, `x+`, `x?` | Zero or more, one or more, zero or one |
| `x{n}`, `x{n,}`, `x{n,m}` | Exactly `n`, at least `n`, from `n` to `m` (at most 1000) |
| `x*?`, `x+?`, `x??`, `x{n,m}?` | The same, lazy: as few as possible |
| `(?i)`, `(?m)`, `(?s)`, `(?i-s)` | Flags until the end of the enclosing group: ignore case, multi-line `^` and `$`, `.` matches `\n`. `-` turns flags off |
| `(?i:x)` | Flags for `x` only |

Ignoring case covers ASCII, Latin-1, Greek and Cyrillic letters. A `{` that does not start a
repetition, as in `x{y`, is a literal brace. Look-around and back-references are not
supported: they cannot be matched without backtracking.

## Functions

| | |
|---|---|
| `regex.compile(pattern, ignore_case = false): Result<Regex>` | Compiles a pattern. `ignore_case: true` is the same as starting it with `(?i)` |
| `regex.escape(text): String` | `text` with every character that means something in a pattern escaped, so that it matches itself |

## `Regex`

A compiled pattern. It holds no state while matching, so one value can be used by many
threads; `print(re)` shows the pattern.

| | |
|---|---|
| `re.is_match(text): bool` | Whether the pattern matches anywhere in `text`. The fastest test |
| `re.find(text): Match?` | The first match |
| `re.find_at(text, start): Match?` | The first match at byte `start` or later; `^` and `\b` still see the text before `start` |
| `re.find_all(text): List<Match>` | Every match from left to right, none overlapping. An empty match right where the previous match ended is skipped |
| `re.count(text): i64` | How many matches `find_all` gives |
| `re.replace(text, with): String` | `text` with every match replaced, as `str.replace` replaces every occurrence |
| `re.replace_first(text, with): String` | `text` with the first match replaced |
| `re.replace_with(text, f): String` | Every match replaced by what `f: fn(Match): String` returns for it |
| `re.split(text): List<String>` | The pieces between matches, including empty ones, as `str.split` gives them |
| `re.pattern(): str` | The pattern as written |
| `re.group_count(): i64` | The number of capture groups, not counting the whole match |
| `re.group_index(name): i64?` | The number of a named group |

In `with`, `$0` is the whole match, `$1` or `${1}` a group, `${name}` a named group and `$$`
a dollar sign. A group that did not take part puts in nothing; a `$` followed by anything
else is left as it is.

## `Match`

A match owns copies of what it matched, so it can outlive the text.

| | |
|---|---|
| `m.start(): i64`, `m.end(): i64` | The byte offsets where the match starts and just after it ends |
| `m.text(): str` | The matched text |
| `m.group(i): String?` | What group `i` matched; group 0 is the whole match. `None` for a group that did not take part or does not exist |
| `m.named(name): String?` | What a named group matched |
| `m.span(i): (i64, i64)?` | Where group `i` starts and ends |
| `m.len(): i64` | The number of groups, counting the whole match |

`print(m)` shows `Match(4..14, "2024-03-09")`.

## Errors

`compile` returns an error that names the byte offset in the pattern where the problem is:

```
invalid regex at byte 1: `(` is never closed
invalid regex at byte 2: two quantifiers in a row; put the first in a group
invalid regex at byte 1: the range `z-a` is backwards
invalid regex at byte 0: unknown escape `\q`
invalid regex at byte 0: look-ahead is not supported
invalid regex: the pattern is too large once its repetitions are written out
```

A pattern may have at most 100,000 instructions once its repetitions are written out, so
`(?:a{1000}){1000}` is refused rather than allowed to use a lot of memory. The size is worked
out before anything is written, and parts that come to nothing, as in `(?:(?:){1000}){1000}`,
are not written at all, so compiling any pattern takes time in proportion to its length plus
its instructions.

## How long matching takes

For a text of `n` bytes and a pattern of `m` instructions once compiled (about one per
character of the pattern, more for counted repetitions):

- **`is_match`, `find`, `find_at`**: at most `n × m` steps, whatever the pattern and the text.
  There is no backtracking, so patterns such as `(a+)+$` that take exponential time elsewhere
  are linear here.
- **Groups** do not multiply that. The search first finds where the match is, keeping only
  where each thread started; then, if the pattern has groups, it runs once more over the match
  alone to find them. In that second run threads share their group positions until one of them
  records a new one, so it costs `k × m` for a match of `k` bytes, plus a copy of the group
  positions each time a thread records one while others share them: `k × g × g` at worst for
  `g` groups, when nearly every instruction is a group boundary.
- **`find_all`, `count`, `replace`, `replace_with` and `split`** search again from the end of
  each match. That is linear in total for almost every pattern, but where a preferred
  alternative has to read far ahead before it fails, as `x*y` in `x*y|x` on a long run of `x`
  with no `y`, each search reads to the end of the text again, and the total is `n × n × m`:
  about 6 s for 20,000 bytes of `x`. RE2 and Rust's `regex` have the same bound. When the text
  is untrusted and the pattern has this shape, limit the length of the text.

A compiled pattern may have at most 100,000 instructions, and at most 1,048,576 group
positions in all (instructions times twice the groups), so its memory stays small.

## Notes

- When a repeated group can match empty text, as in `(a*)*`, which pass of the group its
  capture reports can differ from a backtracking engine. Where the whole match is, can too,
  for nested repetitions of groups that match empty text.
- A search allocates its working space once, however many matches it finds, and each `Match`
  costs two small allocations. `count`, `split`, `replace` and `replace_first` make no `Match`
  at all, and work out groups only for a replacement with a `$` in it.
