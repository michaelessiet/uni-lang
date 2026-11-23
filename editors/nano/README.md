# Uni for GNU nano

`uni.nanorc` colours `.uni` files in nano. Add to `~/.nanorc`:

```
include "/path/to/uni-lang/editors/nano/uni.nanorc"
```

It marks keywords, constants, types, calls, numbers, attributes, strings with their
escapes, characters and comments, and sets `//` for the comment command (`M-3`).

nano matches one regular expression per colour, line by line, so this is the roughest of
the grammars: a `{expr}` in a string is coloured as string, a keyword before a colon
(`type: str`) is coloured as a keyword, and `//` after a space inside a string is taken
for a comment.

## Test

There is no test suite. The file was loaded in nano 7.2 on the shared fixture and nano
reported no mistakes in it; the colours were not checked.
