# 0025: A project's assets are the files of its `assets` folder

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 12.3 (new); `std assets` and `ui.asset`; E0510; `uni lsp`
  completion, hover and definition for asset paths; docs/proposals/platforms.md section 8;
  the pull request that adds this record

## Context

A program that shows a logo read it with `ui.load_picture("logo.png")`, a path from the
current folder. That works under `uni run` from the project's folder and nowhere else: a built
executable run from elsewhere, or a macOS app opened from the Finder (whose current folder is
`/`), finds nothing, and a misspelt name is found only when the picture fails to show. On iOS
and Android the files will be inside the bundle or the APK, not files at all.

React and React Native make this simple: save the image beside the code, name it, and the
bundler checks the name and ships the file. Decision 0023's plan (docs/proposals/platforms.md,
section 8) asked for the same, through an `[assets]` table in `uni.toml`.

## Decision

A project's assets are the files of the `assets` folder at its root: where `uni.toml` is,
else the entry file's folder. Nothing declares them. A program names one by its path in the
folder:

```uni
const words = assets.text("words/welcome.txt")?
Image(ui.asset("logo.png"), "Logo")
```

- **Checked when compiling.** The path given to `assets.read`, `assets.text` and `ui.asset` is
  written out as a string, and names a file of the folder (a PNG for `ui.asset`); otherwise it
  is E0510, which names the nearest file when there is one. `assets.read_named` takes a path
  made while running, unchecked, for files chosen by data (a language, a level).
- **Read from the folder while developing.** `uni run`, `uni test` and `uni dev` read the
  folder when the program asks, so a changed file needs no new build; `uni dev` starts the
  program again when one changes.
- **Inside the program once built.** `uni build` writes every file of the folder into the C
  it compiles, as arrays, so the executable needs nothing beside it, wherever it is opened
  from.
- **One way to read.** Either way the program calls the same two C functions
  (`uni_asset_size` and `uni_asset_copy`), written for each program by the compiler: from its
  arrays, or from the folder, whose path it holds.
- **Editors.** `uni lsp` completes the path in these calls from the folder, a part at a time,
  shows a file's kind and size (and an image's pixels) on hover, and goes to the file.

The checker knows the three functions by name (`assets.rs`, `FUNCTIONS`). They are the
standard library's, so a program's own functions with the same names are not checked.

## Alternatives

- **An `[assets]` table in `uni.toml`** (the proposal's plan), listing folders and which to
  embed. It adds a step React Native does not have, and one more thing to keep in step with
  the files. A folder found by its name covers every case this needs now; the table can come
  back for files outside it or files left out of the executable.
- **Paths including the folder** (`assets.read("assets/logo.png")`). Longer at every use, and
  the first part could only ever be `assets`.
- **`import logo from "./logo.png"`, as React does.** A module system for files gives each a
  name in the code, but Uni's imports name modules, not files, and a string is what editors
  complete and what `read_named` can build.
- **Reading from beside the executable.** No compiling of large files into C, but a plain
  executable would no longer be one file, and each platform has its own place (`Resources/`,
  the APK); that placement is for the iOS and Android builds, behind the same two functions.
- **Embedding only the files the code names.** Smaller executables, but `read_named` could then
  miss a file that `uni run` finds; every file goes in, so the two agree.

## Consequences

- A built program grows by its assets, and its C by up to four times their size, since most bytes
  are written as escapes. Large media wants the later placement beside the program.
- Assets are only the entry project's: a dependency's own `assets` folder is not reached yet.
- `ui.asset` shows PNG files only until the planned decoders land.
- `uni dev` starts the program again when an asset changes, losing its state; keeping it waits
  on `ui` taking part in `uni dev`'s reloading.
