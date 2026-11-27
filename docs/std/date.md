# `date`

Dates and times on the Gregorian calendar, to the millisecond, in UTC or at a fixed offset
from it. Written in Uni ([`compiler/std/date.uni`](../../compiler/std/date.uni)). For
timing code, use [`time.now_ms`](time.md), which never jumps.

```uni
import date

fn main(): Result<void> {
    const d = date.parse("2024-03-09T14:05:00.250+01:00")?
    print(d)
    print("{d.year}-{d.month}-{d.day} {d.hour}:{d.minute} offset {d.offset_min}")
    print("{d.weekday()}, day {d.day_of_year()} of the year")
    print(d.to_utc().to_iso())
    print(d.add_days(30).date_text())
    print(d.unix_ms())

    const leap = date.ymd(2024, 2, 29)?
    print("{leap.date_text()} {date.is_leap_year(2024)} {date.days_in_month(2023, 2)}")
    match date.ymd(2023, 2, 29) {
        Ok(_) => print("unexpected")
        Err(e) => print(e.message)
    }
    print(date.from_unix_ms(0))
    print(date.at_offset(0, -300))
}
```

```
2024-03-09T14:05:00.250+01:00
2024-3-9 14:5 offset 60
Saturday, day 69 of the year
2024-03-09T13:05:00.250Z
2024-04-08
1709989500250
2024-02-29 true 28
there is no date 2023-02-29
1970-01-01T00:00:00Z
1969-12-31T19:00:00-05:00
```

## Functions

| Function | Gives |
|---|---|
| `date.now(): DateTime` | The current moment in UTC |
| `date.now_local(): DateTime` | The current moment in the computer's time zone |
| `date.unix_ms(): i64` | Milliseconds since 1970-01-01T00:00:00Z, now |
| `date.from_unix_ms(ms: i64): DateTime` | That moment in UTC |
| `date.at_offset(ms: i64, offset_min: i64): DateTime` | That moment at `offset_min` minutes east of UTC |
| `date.ymd(year, month, day): Result<DateTime>` | Midnight UTC on that day; an error if there is no such day |
| `date.parse(text: str): Result<DateTime>` | ISO 8601: `2024-03-09`, `2024-03-09T14:05`, `2024-03-09T14:05:00`, with optional `.250` milliseconds (more digits are dropped) and `Z`, `+01:00`, `+0100` or `+01`. A space may stand for the `T`, as databases write it. A time without a zone is UTC |
| `date.is_leap_year(year): bool` | |
| `date.days_in_month(year, month): i64` | |

## `DateTime`

A struct with the fields `year`, `month` (1 to 12), `day`, `hour`, `minute`, `second`, `ms`
and `offset_min` (minutes east of UTC), all `i64`. `DateTime { year: 2024, month: 3, day: 9 }`
makes one directly; the time fields default to 0.

| Method | Gives |
|---|---|
| `d.unix_ms(): i64` | Milliseconds since 1970-01-01T00:00:00Z |
| `d.weekday(): Weekday` | `Monday` to `Sunday`, an enum that prints its name |
| `d.day_of_year(): i64` | From 1 |
| `d.add_ms(ms): DateTime`, `d.add_days(days): DateTime` | Later (or earlier, with a negative number), at the same offset |
| `d.to_utc(): DateTime` | The same moment in UTC |
| `d.to_iso(): String` | ISO 8601, as `2024-03-09T14:05:00.250Z`; milliseconds only when not 0. `print(d)` shows this |
| `d.date_text(): String` | `YYYY-MM-DD` |

`DateTime` values compare with `==` field by field, so two values for the same moment at
different offsets are not equal; compare `d.unix_ms()` instead.

## Errors

`date.ymd` fails with `there is no date 2023-02-29`, and `date.parse` with
`invalid date: "<text>"` when the text is not one of the forms above. Nothing here blocks.
A `DateTime` made by hand is not checked: `ymd` is the checked way to make one.
