# `assets`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import assets` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

The files a program ships with: images, text, data. Save them in the `assets` folder at the
root of the project (beside `uni.toml`, else beside the entry file) and use them by their path
in it. There is nothing to declare. SPEC.md section 12.3;
[`compiler/std/assets.uni`](../../compiler/std/assets.uni);
[`examples/30_assets`](../../examples/30_assets).

```
app/
  uni.toml
  main.uni
  assets/
    logo.png
    words/welcome.txt
```

```uni
@experimental import assets
@experimental import ui

struct App implements ui.Component {
    fn view(self): ui.View<App> {
        return Column() {
            Image(ui.asset("logo.png"), "Logo")
        }
    }
}

fn main(): Result<void> {
    print(assets.text("words/welcome.txt")?)
    ui.run(App {})
}
```

| Function | Gives |
|---|---|
| `assets.read(path: str): Result<List<u8>>` | The file's bytes |
| `assets.text(path: str): Result<String>` | The file's text; an error if it is not UTF-8 |
| `assets.read_named(path: str): Result<List<u8>>` | The bytes of a file whose path is made while running; an error if there is no such file |
| `ui.asset(path: str): ui.Picture` | A picture of a PNG or JPEG file (`.png`, `.jpg` or `.jpeg`), for `Image` ([`ui`](ui.md)); a JPEG is turned upright as its EXIF orientation says |

The three `assets` functions are `@blocking`. `ui.asset` is not: the picture is read the first
time it is shown, and kept.

## Paths

A path is the file's path inside the folder, with `/` between its parts on every system:
`"words/welcome.txt"`, not `"assets/words/welcome.txt"` or `"./words/welcome.txt"`. Files and
folders whose names start with `.` (`.DS_Store`) are not assets.

The path given to `assets.read`, `assets.text` and `ui.asset` is checked when compiling. It is
E0510 when:

- it is not a string written out in the call, such as a variable, or a string with `{...}` in
  it (use `read_named` for those);
- it is empty, starts with `/`, or has a `\`, `.` or `..` part;
- it names a folder;
- the folder has no such file, spelled exactly so: `"Images/Logo.png"` for `images/logo.png` is
  an error on every system, even where the file system would find the file, since the
  executable and the APK look names up byte for byte. The error names the nearest file, when
  one is close, with a fix that writes it;
- for `ui.asset`, the file is not a PNG or a JPEG (by its name: `.png`, `.jpg` or `.jpeg`).

```
error[E0510]: no asset `assets/logo.pgn`
  --> main.uni:6:28
   |
 6 |             Image(ui.asset("logo.pgn"), "Logo")
   |                            ^^^^^^^^^^ there is `assets/logo.png`
suggestion: write "logo.png"
```

## Running and building

`uni run`, `uni test` and `uni dev` read the files from the folder while the program runs, so a
changed file is seen the next time it is read, without compiling again. `uni dev` and
`uni run --watch` start the program again when a file of the folder changes, is added or is
removed (the program's state is not kept across that yet).

`uni build`, and `uni build --app`, put every file of the folder into the executable. The
program reads them from itself, and needs no folder beside it: it works when moved, and when an
app is opened from the Finder, whose current folder is `/`. Every file is put in, used or not,
since `read_named` can name any of them; keep files the program does not read out of the folder.
A file of the folder that cannot be read stops the build.

`read_named` takes the same names either way: under `uni run` too, a path that leaves the folder
(`"../main.uni"`, `"/etc/hostname"`), names a folder or a file whose name starts with `.`, or has
an empty part, is not an asset and gives an error, as it does in the built program.

An Android app (`uni build --app --target android`) is the exception: the files are the APK's
`assets/`, beside the program rather than in it, and the program reads them from there with
Android's `AAssetManager`, as Android apps do ([Android apps](../guide/building.md#android-apps)).

## Editors

In `uni lsp`, typing in the string of `assets.read`, `assets.text` or `ui.asset` completes the
folder's folders and files, one part at a time (only PNG and JPEG files for `ui.asset`). Hovering over
the string shows the file's kind and size, and an image's size in pixels; going to its
definition opens the file.

## Not yet

- Only the entry project's `assets` folder: a dependency's own assets are not reached.
- `ui.asset` shows PNG and JPEG files only; WebP and SVG are planned
  ([docs/proposals/platforms.md](../proposals/platforms.md), section 8).
- `logo@2x.png` beside `logo.png` is not chosen for the screen's scale yet.
- iOS builds, which will read from the bundle.
