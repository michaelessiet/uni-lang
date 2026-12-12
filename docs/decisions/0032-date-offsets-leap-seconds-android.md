# 0032: Offsets keep their seconds, a leap second is the moment after it, and Android's zones are read

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 13 (`date`); `std date`: `DateTime.offset_extra_ms`,
  `Zone.offset_ms_at`, `date.zone_from_tzdata`, `date.parse` and `parse_format` with second 60,
  `date.zone` and `date.local_zone` on Android; docs/std/date.md

## Context

`DateTime` keeps its offset from UTC in whole minutes, `offset_min`, and a `Zone` gave its
offsets rounded down to minutes. Before standard time zones, places kept local mean time, whose
offsets were not whole minutes: Paris was 9 min 21 s east of UTC until 1911. So
`paris.local(1900, 1, 1)` came back as `1899-12-31T23:59:39+00:09`: the wall clock asked for was
not the one shown, and every date before the 1930s in most zones was off by up to a minute.

`date.parse` took a second of 60 in any minute. `14:05:60Z` was kept as written, so `to_iso`
printed `14:05:60` while `unix_ms` gave 14:06:00: two answers for one value.

Android has no `/etc/localtime` and no `/usr/share/zoneinfo`: the zone the user chose is a
system property, `persist.sys.timezone`, and the database is one file (bionic's `tzdata`), so
`date.local_zone()` silently gave UTC and `date.zone(name)` always failed there, while the C
library, and so `date.now_local()`, knew better.

## Decision

- **Offsets keep their seconds.** `DateTime` gets a field `offset_extra_ms`, default 0: the part
  of the offset beyond `offset_min`, with its sign. A `Zone` fills it in (`z.at`, `z.local`,
  `d.in_zone`), `unix_ms` counts it, `to_iso`, `%z` and `%:z` write it as `+00:09:21` or
  `+000921`, and `parse` reads those back. `Zone.offset_ms_at` gives the exact offset;
  `offset_min_at` is unchanged.
- **A second of 60 is a leap second.** `parse` and `parse_format` take it only in the last minute
  of a day in UTC, and give the moment after it (`2016-12-31T23:59:60Z` is
  `2017-01-01T00:00:00Z`), which is how Unix time counts it. Anywhere else it is an error.
- **Android.** `date.zone` reads the zone from Android's one-file database
  (`/apex/com.android.tzdata/etc/tz/tzdata`, then `/apex/com.android.runtime/etc/tz/tzdata`,
  then `/system/usr/share/zoneinfo/tzdata`) when it is not in a zoneinfo folder, and
  `date.zone_from_tzdata(name, bytes)` reads one from such a file's contents. `date.local_zone`,
  when there is no `TZ` and no `/etc/localtime`, reads the property with bionic's
  `__system_property_get` (an `extern fn` kept for Android only by `@target`) on Android, and
  fails when it is not set or names no zone in the database. On other systems it still gives UTC,
  as the C library does.

## Alternatives

- **An offset in seconds or milliseconds instead of `offset_min`.** Cleaner, but it changes a
  field of a stable struct that programs read and write. A second field with a default keeps
  every program that names `offset_min` working, and is 0 for every date after the 1970s.
- **Rounding the offset to a minute.** The wall clock would still not be the one asked for, and
  going back to `unix_ms` would not give the same moment.
- **Keeping 60 as written and making `unix_ms` agree.** A `DateTime` would then hold a time no
  Unix clock has, and comparing it with others would need care everywhere. Refusing 60 outright,
  as some libraries do, would reject timestamps that are correct.
- **Running `getprop`.** Starting a process to read a setting is slow, can be refused, and is
  not something a library should do behind a call. Reading the property through the C library
  is what bionic does itself.
- **UTC when Android names no zone.** That is the silent wrong answer this replaces; an error
  says what is missing.

## Consequences

`DateTime` values made by a `Zone` for dates before standard time compare unequal to the ones
made before this change, and print their offset with seconds. Text with `:60` outside the last
minute of a UTC day is now an error. Nothing was run on an Android device: the property read is
checked by building for Android, and the database file by a test that lays one out from the
system's zone files.
