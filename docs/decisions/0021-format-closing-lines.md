# 0021: A line that starts by closing a bracket goes back to the line that opened it

- Status: accepted
- Date: 2026-12-04
- Changes: SPEC.md section 19 (`<!--§19/fmt-indent-->`); `compiler/src/fmt.rs`; the formatter
  test `compiler/tests/fmt/closing_lines`; four files the new rule reformats; the commit that
  adds this record.

## Context

The formatter indents by levels, one for each line that leaves brackets open, however many it
opened. A line that started by closing one of two brackets a line had opened kept the level,
so the closing line stayed indented:

```uni
feed(produce: (give) => {
    give("one")
    }, each: (s: str) => print(s))
```

and a level opened on a continued line was indented from the level count, not from that line,
so a list given to a method on a line of its own lined up with the method:

```uni
Text("notes")
    .context_menu([
    MenuItem("Rename"),
])
```

Both came up writing the `ui` tests of milestone U3, where a closure followed by more arguments,
and a modifier taking a list, are common; the only way out was rewriting the code.

## Decision

A level remembers the indentation of the line that opened it. What is inside goes one level
past that line, and a line that starts by closing one of its brackets goes back to that line's
indentation. When a line closes, part way through, the level it was indented by (wrapped
arguments ending in `) {`), what it opens is indented from that level's line, as before.

## Alternatives

- **Leave it, and tell people to avoid the shapes.** The shapes are what the `ui` module's
  calls look like; a canonical format should make them read well.
- **Count brackets, not lines.** Each bracket a level of its own would indent
  `feed(produce: (give) => {` two levels deep, which no style guide does.

## Consequences

Four files of the repository changed (a closing `}` or `})` moved left, and two menu items
right); a program formatted before may be reformatted once. Formatting stays idempotent and
keeps every token, as the formatter's own check requires.
