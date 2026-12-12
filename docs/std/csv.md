# `csv`

Comma-separated values (RFC 4180): reading records from text, from a file one at a time, or from
pieces as they arrive, and writing them with quotes where needed. Written in Uni
([`compiler/std/csv.uni`](../../compiler/std/csv.uni)).

```uni
import csv

fn main(): Result<void> {
    const text = "name,langs,since\nAda,\"uni, c\",1843\n\"Grace \"\"Amazing\"\" Hopper\",cobol,1959\n"
    for row in csv.parse(text)? {
        print(row)
    }

    const t = csv.parse_table(text)?
    print("{t.header} {t.get(1, "since")}")

    print(csv.format_row(["id", "note, with a comma", "say \"hi\""]))
    const tsv = csv.Options { delimiter: '\t' }
    print(csv.parse("a\tb\n", tsv)?)
}
```

```
["name", "langs", "since"]
["Ada", "uni, c", "1843"]
["Grace \"Amazing\" Hopper", "cobol", "1959"]
["name", "langs", "since"] Some("1959")
id,"note, with a comma","say ""hi"""

[["a", "b"]]
```

Large files are read a record at a time, in little memory:

```uni
import csv

fn main(): Result<void> {
    var r = csv.open("big.csv")?
    var total = 0
    while const row = r.next()? {
        total += i64.parse(row[2]) ?? 0
    }
    print(total)

    var w = csv.create("out.csv")?
    w.write_row(["id", "total"])?
    w.write_row(["1", "{total}"])?
    w.close()?
}
```

## Reading

| Function | Gives |
|---|---|
| `csv.parse(text, options = Options {}): Result<List<List<String>>>` | Every record |
| `csv.parse_table(text, options): Result<Table>` | The first record as the header, then the rest |
| `csv.open(path, options): Result<Reader>` | A reader over a file. `@blocking` |
| `csv.reader(f: file.File, options): Reader` | A reader over a file already open |
| `csv.decoder(options): Decoder` | A reader for pieces that arrive one by one |

Fields in quotes may hold the delimiter, line breaks and quotes written twice. Records end at
`\n` or `\r\n`; empty lines are skipped; a last line without a line break counts. A UTF-8
byte-order mark (U+FEFF) at the very start, as spreadsheets write, is skipped.

| | |
|---|---|
| `r.next(): Result<List<String>?>` | A `Reader`'s next record, or `None` after the last. `@blocking` |
| `d.feed(bytes): Result<List<List<String>>>`, `d.feed_text(text)` | A `Decoder`'s records completed by this piece |
| `d.finish(): Result<List<List<String>>>` | The last record, if the data did not end with a line break |
| `t.header`, `t.rows` | A `Table`'s parts |
| `t.column(name): i64?`, `t.get(row, name): String?` | A column's position; one field by row and column name |
| `t.maps(): List<Map<String, String>>` | Each record as a map from column names to fields |

## Writing

| Function | Gives |
|---|---|
| `csv.format_row(fields: [str], options): String` | One record with its line break |
| `csv.format(rows: [List<String>], options): String` | Every record |
| `csv.create(path, options): Result<Writer>` | A writer to a new (or emptied) file, buffered. `@blocking` |

A field is quoted when it holds the delimiter, the quote, a line break or the comment byte, or
starts or ends with a space or a tab. A record of one empty field is written `""`, since an
empty line would be skipped when read back. A `Writer` has `write_row(fields)`, `flush()` and
`close()`; call `close` at the end.

## `Options`

| Field | Default | |
|---|---|---|
| `delimiter: u8` | `','` | `'\t'` for tab-separated values, `';'` as some spreadsheets write |
| `quote: u8` | `'"'` | |
| `comment: u8` | 0 | Lines starting with it are skipped; 0 for none |
| `trim_leading_space: bool` | false | Drops spaces and tabs at the start of unquoted fields |
| `same_length: bool` | false | Every record must have as many fields as the first |
| `max_record: i64` | 0 | The longest record allowed when reading, in bytes; 0 for no limit. Set it for input from outside |
| `crlf: bool` | false | Write `\r\n` instead of `\n` |

## Errors

Errors name the line: `invalid CSV on line 4: a quoted field is not closed`,
`text after the closing quote of a field`, `a field is not valid UTF-8`,
`3 fields where the first record has 2`, `a record is longer than 1000000 bytes`.
