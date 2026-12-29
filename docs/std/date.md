# `date`

Dates and times on the Gregorian calendar, to the millisecond, in UTC, at a fixed offset
from it, or in a time zone of the IANA database. Written in Uni ([`compiler/std/date.uni`](../../compiler/std/date.uni)). For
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
| `date.parse(text: str): Result<DateTime>` | ISO 8601: `2024-03-09`, `2024-03-09T14:05`, `2024-03-09T14:05:00`, with optional `.250` milliseconds (more digits are dropped) and `Z`, `+01:00`, `+0100` or `+01`, or an offset with seconds as `to_iso` writes one, `+00:09:21` or `+000921`. A space may stand for the `T`, as databases write it. A time without a zone is UTC. Second 60 is a leap second, below |
| `date.is_leap_year(year): bool` | |
| `date.days_in_month(year, month): i64` | |

## `DateTime`

A struct with the fields `year`, `month` (1 to 12), `day`, `hour`, `minute`, `second`, `ms`,
`offset_min` (minutes east of UTC) and `offset_extra_ms`, all `i64`. `DateTime { year: 2024,
month: 3, day: 9 }` makes one directly; the time fields default to 0. `offset_extra_ms` is the
part of the offset that is not whole minutes, with the same sign as `offset_min`, and is 0 but
for the local mean time places kept before standard time zones: Paris was 9 min 21 s east of
UTC until 1911, so `date.zone("Europe/Paris")?.local(1900, 1, 1)` is
`1900-01-01T00:00:00+00:09:21`, with `offset_min` 9 and `offset_extra_ms` 21000. `to_iso`,
`%z` and `%:z` write such an offset with its seconds, and `parse` reads it back.

A second of 60 is read (by `parse` and `parse_format`) only where there can be a leap second,
in the last minute of a day in UTC (`23:59:60Z`, `00:59:60+01:00`), and gives the moment after
it, as Unix time has no leap seconds: `2016-12-31T23:59:60Z` reads as `2017-01-01T00:00:00Z`.
Elsewhere it is an error.

| Method | Gives |
|---|---|
| `d.unix_ms(): i64` | Milliseconds since 1970-01-01T00:00:00Z |
| `d.weekday(): Weekday` | `Monday` to `Sunday`, an enum that prints its name |
| `d.day_of_year(): i64` | From 1 |
| `d.add_ms(ms): DateTime`, `d.add_days(days): DateTime` | Later (or earlier, with a negative number), at the same offset |
| `d.to_utc(): DateTime` | The same moment in UTC |
| `d.to_iso(): String` | ISO 8601, as `2024-03-09T14:05:00.250Z`; milliseconds only when not 0. `print(d)` shows this |
| `d.date_text(): String` | `YYYY-MM-DD` |

| `d.format(pattern): String` | The date in a `strftime` pattern, below |
| `d.to_rfc2822(): String` | `Sat, 09 Mar 2024 14:05:00 +0100`, as email headers write it |
| `d.to_http(): String` | `Sat, 09 Mar 2024 13:05:00 GMT`, as HTTP headers write it, always in UTC |
| `d.in_zone(zone): DateTime` | The same moment as the clocks in a `Zone` show it |

`DateTime` values compare with `==` field by field, so two values for the same moment at
different offsets are not equal; compare `d.unix_ms()` instead.

## Patterns

`d.format(pattern)` writes and `date.parse_format(text, pattern)` reads these directives; other
characters stand for themselves.

| Directive | | Directive | |
|---|---|---|---|
| `%Y` | `2024` | `%H` | hour, `14` |
| `%y` | `24` (reading: 69 to 99 are 19xx) | `%I`, `%p` | hour on a 12-hour clock, `02`, and `AM` or `PM` |
| `%m` | `03` | `%M`, `%S` | minute, second |
| `%d`, `%e` | `09`, ` 9` | `%L` | milliseconds, `250` |
| `%b`, `%B` | `Mar`, `March` | `%f` | reading only: a fraction of a second, any number of digits |
| `%a`, `%A` | `Sat`, `Saturday` | `%z`, `%:z` | `+0100`, `+01:00` (`+000921`, `+00:09:21` with seconds) |
| `%j` | day of the year, `069` | `%Z` | `UTC`, or the offset as `+01:00` |
| `%u` | day of the week, 1 for Monday | `%s` | seconds since 1970-01-01T00:00:00Z |
| `%F` | `%Y-%m-%d` | `%T`, `%R` | `%H:%M:%S`, `%H:%M` |
| `%%` | `%` | `%-d`, `%-m`, `%-H`, `%-I`, `%-M`, `%-S`, `%-j` | the number without padding: `9`, `3` |

```uni
const d = date.parse_format("09/Mar/2024:14:05:00 +0100", "%d/%b/%Y:%H:%M:%S %z")?
print(d.format("%A %-d %B %Y at %-I:%M %p"))     // Saturday 9 March 2024 at 2:05 PM
```

When reading, a space in the pattern takes any run of spaces, even none; names of months and
days are read in any case, in full or by their first three letters; `%z` also takes `Z`, `UTC`,
`GMT`, `UT` and the North American zone names of RFC 2822 (`EST`, `PDT` and so on). Fields the
pattern does not give are those of 1970-01-01T00:00:00Z.

| Function | Reads |
|---|---|
| `date.parse_format(text, pattern): Result<DateTime>` | A date in any pattern |
| `date.parse_rfc2822(text): Result<DateTime>` | `Sat, 9 Mar 2024 14:05:00 +0100`; the day name and the seconds may be left out |
| `date.parse_http(text): Result<DateTime>` | `Sun, 06 Nov 1994 08:49:37 GMT`, and the older `Sunday, 06-Nov-94 08:49:37 GMT` and `Sun Nov  6 08:49:37 1994` |

## Time zones

A `Zone` knows the offsets a place's clocks have used and will use, with summer time and the
abbreviations. `date.zone` reads one from the system's copy of the IANA time zone database.

```uni
import date

fn main(): Result<void> {
    const paris = date.zone("Europe/Paris")?
    const noon = date.parse("2024-07-01T12:00:00Z")?
    print(noon.in_zone(paris))
    print(paris.abbreviation_at(noon.unix_ms()))
    print(paris.local(2024, 12, 24, 18, 30)?)
    print(paris.local(2024, 3, 31, 2, 30)?)    // the clocks skipped from 2:00 to 3:00
}
```

```
2024-07-01T14:00:00+02:00
CEST
2024-12-24T18:30:00+01:00
2024-03-31T03:30:00+02:00
```

| Function | Gives |
|---|---|
| `date.zone(name): Result<Zone>` | The zone `Europe/Paris`, `America/New_York` and so on, from `TZDIR` or `/usr/share/zoneinfo`, or on Android from the system's one-file database (`/apex/com.android.tzdata/etc/tz/tzdata`, or `/system/usr/share/zoneinfo/tzdata` before Android 10). `@blocking` |
| `date.local_zone(): Result<Zone>` | The computer's zone, from `TZ` or `/etc/localtime`; UTC when neither says, as the C library takes it. Android has neither: there it is the zone the settings name (the system property `persist.sys.timezone`), and an error when that is not set or not in the database. `@blocking` |
| `date.utc_zone(): Zone`, `date.fixed_zone(name, offset_min): Zone` | Zones that never change |
| `date.zone_from_tzif(name, bytes): Result<Zone>` | A zone from the contents of a compiled zone file (RFC 8536), as one shipped with a program |
| `date.zone_from_tzdata(name, bytes): Result<Zone>` | The zone `name` from the contents of Android's one-file database; an error if it is not there |
| `date.zone_from_posix(name, rule): Result<Zone>` | A zone from a POSIX `TZ` rule, as `CET-1CEST,M3.5.0,M10.5.0/3` |

| Method | Gives |
|---|---|
| `z.at(unix_ms): DateTime` | That moment as the zone's clocks show it |
| `z.local(year, month, day, hour = 0, minute = 0, second = 0, ms = 0): Result<DateTime>` | The moment the clocks show that time. Shown twice (clocks going back): the first. Skipped (clocks going forward): as many minutes later as were skipped |
| `z.offset_min_at(unix_ms): i64` | The offset east of UTC, in minutes, rounded down |
| `z.offset_ms_at(unix_ms): i64` | The offset east of UTC, in milliseconds: exact, for the offsets of local mean time that were not whole minutes |
| `z.abbreviation_at(unix_ms): String` | `CET`, `CEST`, `EST` |
| `z.is_summer_at(unix_ms): bool` | Whether summer time is in use |
| `z.name` | The name it was read by |

Times after the last change listed in a zone file follow the rule at its end, so dates far in
the future get summer time right. A `DateTime` keeps only its offset, not its zone: to add a day
and stay on the zone's clocks, add to `unix_ms()` and use `z.at` again, or use `z.local`.

## Errors

`date.ymd` fails with `there is no date 2023-02-29`, and `date.parse` with
`invalid date: "<text>"` when the text is not one of the forms above; `parse_format` with
`invalid date: "<text>" does not match "<pattern>"`; `zone` with
`unknown time zone "Mars/Olympus": it is not in the time zone database`; `local_zone` on
Android also with `the system does not say its time zone: persist.sys.timezone is not set`.
Only `zone` and `local_zone` block.
A `DateTime` made by hand is not checked: `ymd` is the checked way to make one.
