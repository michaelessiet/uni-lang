# `watch`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release: how batches are coalesced, and what is reported for a file replaced by a
> rename, may change as the module is used. Importing it warns (W0003) unless the import is
> written `@experimental import watch` or the package sets `experimental = true` under
> `[features]` ([docs/stability.md](../stability.md)).

Watching files and folders for changes made by this program or any other: an editor saving a
file, a build writing its output, a folder removed. Written in Uni
([`compiler/std/watch.uni`](../../compiler/std/watch.uni)), over inotify on Linux and FSEvents
on macOS.

```uni
@experimental import watch

async fn main(): Result<void> {
    // Opening walks the tree, which is work for a worker thread.
    const w = await spawn(() => watch.open("src"))?
    while true {
        for e in await w.receive()? {
            print(e)          // "modified src/main.uni", "renamed src/a.uni to src/b.uni"
        }
    }
}
```

## How it works

`open` watches a folder, with every folder under it unless `recursive` is false, or one file.
A `Watcher` gives what changed in **batches**: `receive` waits for the next batch in the event
loop beside the other tasks, and `receive_blocking` on a thread.

A batch is what happened until nothing more had happened for `debounce_ms` (50 by default),
but no longer than ten times that, so that a steady stream of changes still gives batches.
Within a batch each path appears once, in the order it first changed:

| What happened in the batch | The event |
|---|---|
| Written several times | `Modified` once |
| Made, then written | `Created` |
| Made, then removed | Nothing |
| Removed, then made again (an editor's save) | `Modified` |
| Made under another name and renamed over it (an atomic write) | `Created` |
| Renamed, then renamed again | One `Renamed` from the first name to the last |

A **file** is watched through its folder, so a file replaced by a rename (as editors and atomic
writes replace it), or removed and made again, is still followed; changes to the folder's other
files are not reported.

When the system loses changes, because they came faster than the program took them (inotify's
queue holds `/proc/sys/fs/inotify/max_queued_events` of them, 16384 by default), a batch holds
a `Rescan` event: what is under its path must be read again. The changes a watcher holds for
the program are limited too, to 8 MB of paths (`UNI_WATCH_QUEUE_MAX`, in bytes, sets another
limit): past it they are dropped for one `Rescan` of the watched path, rather than held without
end while the program does not take them. This is what bounds a macOS watcher, whose FSEvents
stream has no limit of its own.

On Linux each folder of a watched tree uses one of the system's inotify watches, of which a
user has a limited number (`/proc/sys/fs/inotify/max_user_watches`); `open` fails when they run
out. A folder made inside a watched tree is watched at once, and what is already in it when its
watch starts is reported as created. On macOS one FSEvents stream watches the whole tree, and
events are delivered by the system's own thread, which the runtime hands to the event loop.

## Functions

| Function | Does |
|---|---|
| `watch.open(path: str, recursive = true, debounce_ms = 50): Result<Watcher>` | Starts watching a folder or a file. `@blocking`: it walks the tree. A missing path is an error: `cannot watch "x": No such file or directory` |
| `watch.backend(): str` | `"inotify"` on Linux, `"fsevents"` on macOS, `""` where `open` cannot watch |

## `Watcher`

A handle: copies refer to the same watcher, which is closed when the last copy is dropped.

| Method | |
|---|---|
| `w.receive(): Task<Result<List<Event>>>` | Waits for the next batch, in async code. Never an empty list |
| `w.receive_blocking(): Result<List<Event>>` | The same, on this thread. `@blocking` |
| `w.close()` | Stops watching, for every copy; a `receive` that is waiting ends with `cannot watch for changes: the watcher was closed`. It takes `w` |

A `receive` that is cancelled (by a `select` that another arm wins) drops the changes it had
gathered for its batch.

## `Event`

| Field | |
|---|---|
| `kind: Kind` | What happened |
| `path: String` | The path that changed; for `Renamed`, the new one. It starts with the path given to `open`; for a watched file, with its folder as written (nothing for a file in the current folder) |
| `from: String?` | For `Renamed`, the old path |
| `is_dir: bool` | Whether the path is a folder, as far as the system said |

An `Event` prints as its kind and path: `created logs/today.txt`, `renamed a.txt to b.txt`.

## `Kind`

| Variant | |
|---|---|
| `Created` | Made, or moved into the watched tree from outside it |
| `Modified` | Its contents or attributes changed |
| `Removed` | Removed, or moved out of the watched tree |
| `Renamed` | Renamed within the watched tree |
| `Rescan` | Changes were lost under the path; read it again |

A `Kind` prints in lower case: `created`.

## Differences between systems

The batches are the same on Linux and macOS, though the systems report differently. inotify
says exactly what happened to each path. FSEvents gives a set of flags per path that gathers
what happened to it lately (a file made a moment ago is still "created" when it is next
written), and may hand over changes from just before the watch began. So on macOS `watch`
decides each change by what is on disk when the event is read and by what it reported before:
a path it reported that still has the same file was modified; a path new to it was created if
its file was made after `open`, and modified if it changed since; a change from before `open`
is not reported. A file made and removed, or made and moved away, before its event is read is
not reported either, as inotify's events would cancel out in the batch.

FSEvents also goes on flagging a file that came by a rename as renamed for a while, so `watch`
does not go by that flag. It follows each file by its inode, which FSEvents gives with each
event: the events with one inode are its moves, from name to name, even when a file was made,
renamed twice and removed before they were read (as `fs.write_text` and then a rename do), or
their two halves came apart. Whether a file came by a rename is told by its times, as a rename
changes its ctime but not its mtime. So a file written atomically (as `fs.write_text` and many
editors write) is reported as on Linux: created where it lands, then modified when written in
place, nothing when it was made and removed at once, and nothing for a rename made just before
`open`.

One case still differs, in the moment `open` starts. FSEvents hands over a rename made just
before `open` after it, with nothing to tell it from one made after, and a file renamed then
and changed or renamed again at once after `open` (a `chmod`, or a rename over a new name) may
be reported as modified or created on macOS, where Linux reports the change, or the rename.
Once its first events have been read, the two agree.

A change made in the moment `open` starts may be reported or not, on either system.
