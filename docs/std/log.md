# `log`: leveled logging

`import log`

Writes log lines to standard error at four levels, `debug`, `info`, `warn` and `error`,
each with a UTC timestamp, a message and `key=value` fields. For services it writes JSON
lines instead, one object per line.

Uni has no mutable globals, so there is no global logger: a program makes a `Logger` and
passes it to what needs it. Copies of a logger, and loggers made from it with `with`, write
to the same place. A logger can be used from any thread, and each line is written whole.

```uni
import log

fn main() {
    const l = log.from_env()
    l.info("listening", [("port", "8080"), ("host", "localhost")])
    const req = l.with([("request", "r-17")])
    req.warn("slow", [("ms", "1200")])
    req.debug("not written unless UNI_LOG=debug")
}
```

writes

```
2024-03-09T14:05:00.250Z INFO  listening port=8080 host=localhost
2024-03-09T14:05:00.251Z WARN  slow request=r-17 ms=1200
```

and with `UNI_LOG_FORMAT=json`

```
{"time":"2024-03-09T14:05:00.250Z","level":"info","msg":"listening","port":"8080","host":"localhost"}
{"time":"2024-03-09T14:05:00.251Z","level":"warn","msg":"slow","request":"r-17","ms":"1200"}
```

## The format

- Text lines are `TIME LEVEL message key=value ...`. A value is put in double quotes when it
  is empty or holds spaces, `"`, `=` or `\`, with `"`, `\`, line breaks and tabs escaped. A
  line break in the message is written `\n`, so every entry is one line.
- JSON lines have `time`, `level` and `msg`, then the fields in order, all as strings. A
  field with one of those three names replaces it.
- The time is UTC with milliseconds, as `date.now().to_iso()` gives it.

## The environment

`log.from_env` reads two variables, so that the level of a program can be changed without
building it again:

| Variable | Values |
|---|---|
| `UNI_LOG` | The minimum level: `debug`, `info`, `warn`, `error` or `off`, in any case |
| `UNI_LOG_FORMAT` | `json` for JSON lines; anything else for text |

An unknown `UNI_LOG` is ignored with a warning line.

## Functions

| | |
|---|---|
| `log.new(level = Level.Info, json = false, time = true): Logger` | A logger that writes to standard error |
| `log.from_env(level = Level.Info, json = false, time = true): Logger` | `new`, with what `UNI_LOG` and `UNI_LOG_FORMAT` say in place of the arguments |
| `log.memory(level = Level.Debug, json = false, time = false): Logger` | A logger that keeps its lines in memory, for tests |
| `log.parse_level(text): Result<Level>` | A level by name, in any case; `warning` and `none` are also accepted |

## `Level`

`enum Level { Debug, Info, Warn, Error, Off }`, in that order, so levels compare with `<`.
`Off` is only for a minimum: nothing is written at it. `print(level)` shows `debug`, `info`
and so on.

## `Logger`

| | |
|---|---|
| `l.debug(message, fields = [])`, `l.info`, `l.warn`, `l.error` | Writes a line at that level, if it is at least the minimum. `fields` are pairs: `[("port", "{port}")]` |
| `l.log(level, message, fields = [])` | The same, with the level as a value |
| `l.is_enabled(level): bool` | Whether a line at `level` would be written, to skip work that only the line needs |
| `l.level(): Level`, `l.set_level(level)` | The minimum level |
| `l.with(fields): Logger` | A logger that adds `fields` to every line, as for a request and its id |
| `l.lines(): List<String>` | The lines a logger from `log.memory` has kept, oldest first |

Only text is written as a field's value; put numbers in with interpolation, as in
`("ms", "{ms}")`.

## Errors

Writing a line cannot fail. `parse_level` returns
`unknown log level "loud"; the levels are debug, info, warn, error and off`.

## Old names

`l.enabled(level)` still works and warns (W0002), and `uni fix` writes `l.is_enabled(level)`:
a method that answers yes or no starts with `is_` ([api-guidelines.md](api-guidelines.md)).
