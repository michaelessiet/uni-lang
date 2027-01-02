# Five platforms from one source

Status: proposed. The scope is decided ([decision 0023](../decisions/0023-five-platforms.md));
the mechanisms below are not, and each gets its own record when it changes SPEC.md.

Uni programs, the command-line ones and those with a `ui` interface alike, build for **Windows,
Linux, macOS, iOS and Android** from the same source, with no changes and no project files per
platform. One command builds for any of them; what differs is said in `uni.toml`, not in code.
The exceptions are the platforms' own libraries (AppKit, the Android SDK, Win32), which a
program reaches through modules for that platform, with a portable fallback (a *shim*) where
the other platforms have none.

This page says how the build works on each platform, how a program chooses code for one, what
the runtime and the `ui` module need on each, and how app icons, images and icons inside the
app are handled. It extends sections 4 and 5.7 to 5.9 of the [ui proposal](ui.md), which plan
macOS, iOS and Android, and replaces its non-goal of Windows and desktop Linux.

## 1. Where things stand

| | Today |
|---|---|
| Linux x86_64, aarch64, riscv64 | Built and run in CI (`docs/guide/building.md`) |
| macOS x86_64, aarch64 | Built and run in CI; `ui` windows with AppKit and Metal; `uni build --app` makes a `.app` (#30) |
| Windows | Refused by `toolchain::parse_target`: the runtime has no Windows code |
| Android aarch64, x86_64 | Command-line programs built with the NDK (`--target android`, Android 10 and later); static builds run on Linux in CI, aarch64 under qemu. APKs with `uni build --app --target android`, run on an Android 10 emulator in CI; `ui` draws in the app's window, with touch, turning and the on-screen keyboard's keys |
| iOS | Refused by `toolchain::parse_target` |
| `ui` | macOS, and a headless Linux renderer (Vulkan on lavapipe) for tests. The macOS layer is `ui/host.macos.uni`, taken only when building for macOS; every other system takes `ui/host.uni`, which paints headless |
| Native code | `[native.target.OS]` in `uni.toml` for `linux`, `macos`, `android`, `ios` |

## 2. The targets

| | Windows | Linux | macOS | iOS | Android |
|---|---|---|---|---|---|
| Triples | `x86_64-windows-gnu`, `aarch64-windows-gnu` | `x86_64-linux-gnu`, `aarch64-linux-gnu` (and musl, riscv64) | `aarch64-apple-darwin`, `x86_64-apple-darwin` | `aarch64-apple-ios`, `aarch64-apple-ios-sim` | `aarch64-linux-android`, `x86_64-linux-android` |
| C compiler | `zig cc` from any machine; clang on Windows | gcc, clang or zig | Xcode's clang | Xcode's clang with the iOS SDK | The NDK's clang |
| Packages | `.exe` with its icon and manifest, in a zip; an MSIX later | AppImage, or a tarball with a `.desktop` file | `.app`, `.dmg`; signed and notarized | `.app` for the simulator, `.ipa` | `.apk`, `.aab` |
| Built on | Any machine | Any machine | A Mac | A Mac | Any machine with the NDK |
| Windowing | Win32 | Wayland, then X11 | AppKit | UIKit | GameActivity |
| GPU | Vulkan | Vulkan | Metal | Metal | Vulkan |
| Text | HarfBuzz, FreeType; fonts found with DirectWrite | HarfBuzz, FreeType; fontconfig | HarfBuzz, CoreText | HarfBuzz, CoreText | HarfBuzz, FreeType; AFontMatcher |
| Input methods | TSF (IMM32 first) | `text-input-v3` on Wayland | `NSTextInputClient` | `UITextInput` | GameTextInput |
| Accessibility | UI Automation | AT-SPI over D-Bus | NSAccessibility | UIAccessibility | AccessibilityNodeProvider |
| Minimum | Windows 10 1809 (ConPTY) | glibc 2.28 | macOS 14 | iOS 16 | Android 10 (API 29) |

Apple's SDKs, `codesign` and `actool` run only on macOS, so macOS and iOS packages need a Mac
(or a macOS CI runner); nothing can change that. Every other target builds from any machine.

**Vulkan on three platforms.** Windows, Linux and Android share the renderer of the headless
tests, so a rendering bug on any of them can be reproduced in Linux CI. Direct3D 12 is the
fallback for Windows machines without Vulkan, only if the numbers show it is needed.

## 3. The build command

```
uni build --app                                  # for this machine
uni build --app --target aarch64-linux-android   # an APK
uni build --app --target x86_64-windows-gnu      # Activity.exe, zipped with its resources
uni run --app --target aarch64-apple-ios-sim     # build, install in the simulator, launch, stream output
```

`uni build` without `--app` keeps making a plain executable (or, for iOS and Android, refuses:
they have no plain executables). `--target` takes a list, `--target macos,windows,android`,
and short names for the usual triple of each platform (`windows`, `linux`, `macos`, `ios`,
`ios-sim`, `android`), building one package for each into `dist/<target>/`.

`uni.toml` holds one `[app]` table for every platform, and a table per platform for what only
that one has:

```toml
[app]
name = "Activity"
id = "dev.example.activity"       # bundle identifier, Android application ID, Windows AppUserModelID
version = "1.2.0"
icon = "assets/icon.png"          # 1024 by 1024 (section 7)
args = ["--window"]               # on the desktop, when opened with none; on iOS and Android, always

[app.macos]
sign = "Developer ID Application: …"
entitlements = "macos.entitlements"

[app.ios]
profile = "ios/dev.mobileprovision"

[app.android]
permissions = ["android.permission.INTERNET"]
icon_foreground = "assets/icon-fg.png"
icon_background = "#1E1E2E"
keystore = "android/release.jks"

[app.windows]
publisher = "CN=Example"          # for an MSIX and its signature

[app.linux]
categories = ["Utility"]          # in the .desktop file
```

Settings for a platform not being built are not read, so a project gains a platform by adding
nothing, or a table. `id`, `name` and `version` are checked against every platform's rules whatever the
target, so a project that builds for one is not refused by another later. For `id` that is
letters and digits, in two or more parts with dots, each part starting with a letter: Apple
refuses `_` and Android refuses `-`.

## 4. Choosing code per target

*Built* ([decision 0024](../decisions/0024-target.md); SPEC.md section 12.2), with these
differences from what follows: `@target` goes on top-level declarations and imports, not on
blocks; a name need not be declared for every system, and using one that is missing on the
system built for is an error that names the systems it has; `os.TARGET` is the system's name as
a `str`, and both branches of an `if` on it are checked. Instead of a module's `@target` on its
first line, a module's file can be named for its systems (`notify.macos.uni`, `notify.apple.uni`,
with `notify.uni` as the fallback), as React Native names its files; `import notify` takes the
one for the system built for. The standard library's own use is still to come.

Today the `ui` module picks its macOS layer while the program runs. That cannot scale: Win32
calls do not compile against Android's headers. The language gains a way to compile code for
some targets only.

```uni
@target(macos, ios) import apple
@target(android) import android

@target(macos, ios)
fn notify(text: String) { apple.notify(text) }

@target(android)
fn notify(text: String) { android.notify(text) }

@target(else)
fn notify(text: String) { log.info(text) }    // the shim
```

- `@target(...)` goes on an `import`, a declaration or a block, and names systems (`windows`,
  `linux`, `macos`, `ios`, `android`), groups (`apple` for macOS and iOS, `desktop`, `mobile`,
  `unix` for all but Windows) or `else`. Code for other targets is parsed and formatted but not
  checked or compiled, so it can name modules that do not exist on this one.
- Declarations of one name with `@target` must cover every target between them, or have an
  `else`: a program that builds for one target is not missing a function on another. `uni check
  --all-targets` checks every branch, and CI runs it.
- `os.TARGET` is a constant (`os.Target.Windows`, ...) for small differences inside a function;
  `if os.TARGET == .Windows { ... }` is decided when compiling, and the branch not taken is not
  checked.
- A module only some systems have says so with `@target` on its first line. Importing it
  without `@target`, in a program built for another system, is an error that names the
  platform and the module, before anything is compiled.

The standard library uses the same mechanism. A module that works everywhere hides the
differences (`std process` over `fork` and `CreateProcessW`). One that cannot work on a platform
is an error for that target when it is imported: `os.process` on iOS, which does not allow
starting processes. `[native.target.OS]` gains `windows`, so C sources and libraries follow the
same targets.

## 5. The runtime on each platform

| Platform | Work |
|---|---|
| Linux, macOS | None: the runtime is written for them |
| Android | Small, as expected (done for command-line programs): the runtime compiled for bionic unchanged except for starting processes, which forks and execs itself, since Android's `posix_spawn` reports a missing program as exit status 127. Android lets programs load its zlib but not its OpenSSL or SQLite, so apps will bring their own. An app's output goes to `logcat` (done) |
| iOS | No processes and no libraries loaded at run time: OpenSSL, zlib and SQLite are linked (zlib and SQLite from the SDK) |
| Windows | Large: threads, an event loop on IOCP in place of epoll and kqueue, `CreateProcessW` with job objects in place of process groups, UTF-16 file APIs and `\` paths, console control events in place of signals, `LoadLibraryW`, ConPTY for terminals |

Windows starts with command-line programs, which are useful on their own, and comes to `ui`
after.

## 6. The `ui` module on each platform

The core (layout, painting, text shaping, accessibility tree, tests) is the same on every
platform. Each platform adds a layer over its windows, input, clipboard and accessibility,
chosen with `@target` when compiling (section 4), not while running.

- **Windows.** A Win32 window whose procedure is an `@export fn`; Vulkan through
  `VK_KHR_win32_surface`; DPI from the per-monitor v2 manifest setting; fonts found and
  fallbacks chosen with DirectWrite, drawn with FreeType; input methods with IMM32 and then TSF;
  UI Automation for screen readers. DirectWrite, TSF and UI Automation are COM interfaces, which
  need COM from Uni the way AppKit needed Objective-C (decision 0022): a design of its own.
- **Linux.** Wayland first (`xdg-shell`, xkbcommon, `text-input-v3`, the data device for the
  clipboard, frame callbacks for the clock), X11 through xcb after. Vulkan, fontconfig and
  AT-SPI. The window and system libraries are loaded at run time, so one executable starts on
  Wayland and X11 desktops and fails clearly where neither is present.
- **macOS, iOS, Android.** As the [ui proposal](ui.md) says, section 4.

## 7. App icons

A project gives one icon, `[app] icon`, a 1024 by 1024 PNG (an SVG once there is a rasteriser,
section 9). The packager makes what each platform needs from it:

| Platform | Made |
|---|---|
| macOS | `AppIcon.icns` with its sizes, 16 to 1024 (done) |
| iOS | An asset catalogue compiled with `actool`, from the one 1024 image; the image must be opaque, which is checked |
| Android | Launcher PNGs at the five densities (48 to 192 pixels), and an adaptive icon from `icon_foreground` and `icon_background` when they are given (layers of 108 dp, 108 to 432 pixels) (done) |
| Windows | A `.ico` holding PNGs of 16 to 256 pixels, compiled into the `.exe` as a resource with its manifest |
| Linux | PNGs of 16 to 512 pixels for the icon theme, named in the `.desktop` file; the AppImage's `.DirIcon` |

A platform table can give its own icon (`[app.macos] icon`), for platforms whose icons have
their own shape: macOS's rounded square with its margin, Android's adaptive layers.

Resizing needs the compiler to read and write PNG. It has no dependencies (its TOML, JSON and
SHA-256 are its own), so it has its own (done, `compiler/src/png.rs`): a decoder for every colour
type, bit depth and interlacing; a resampler with the Mitchell–Netravali filter over
premultiplied colours; and an encoder of 8-bit RGBA with LZ77 and deflate's fixed codes. The
other platforms' sizes and files (`.ico`, Android's densities, Linux's icon theme) come with
their packagers.

## 8. Images and other files the app reads

**The problem.** `ui.load_picture("logo.png")` reads a path from the current folder. That works
under `uni run` and stops working once the app is packaged: opened from the Finder, the current
folder is `/`; on Android the files are inside the APK and are not files at all.

**Assets** (done, decision 0025, SPEC.md section 12.3). A project's assets are the files of
the `assets` folder at its root, with nothing to declare, as a React Native app keeps its
images beside its code. A program names one by its path in the folder:

```uni
@experimental import assets

const bytes = assets.read("notes/welcome.md")?     // Result<List<u8>>
Image(ui.asset("logo.png"), "Logo")                // a ui.Picture
```

The path is checked when compiling (E0510), and editors complete it.

| Where | `assets.read` reads from |
|---|---|
| `uni run`, `uni test`, `uni dev` | The project's folder, so a change shows at once; `uni dev` starts the program again |
| `uni build`, and the macOS app | The executable: a build puts every asset into it, so the program is one file (done) |
| iOS app | The bundle (later) |
| Android | The APK's `assets/`, through `AAssetManager` (done) |
| Windows, Linux | The executable, as now; `resources/` beside it if one file grows too large (later) |

The draft's `[assets]` table, with its `folders` and `embed` lists, is not needed for this: one
folder, found by its name, covers what it did. It can come back if a project needs files
outside the folder, or wants large files left out of the executable.

**Sizes for the screen.** `logo.png`, `logo@2x.png` and `logo@3x.png` are one asset; the window
shows the one closest to its scale, at or above it. Android's densities and Windows' scales
use the same files.

**Formats.** PNG today. JPEG and WebP through the vendored stb_image and libwebp the ui proposal
plans; SVG through a vendored rasteriser (section 9). One decoder on every platform, so an image
looks the same everywhere and in the golden tests.

## 9. Icons inside the app

- **Built in.** `ui.Symbol` is Lucide's icons as vector paths (docs/std/ui.md, "Icons"): sharp
  at every scale, no files, the same on every platform. Adding one is a line in
  `make_icons.py`.
- **A project's own.** SVG files in its assets, shown with `ui.icon_svg("icons/x.svg")`:
  one colour, taken from the theme like a built-in icon, or in the SVG's own colours. The
  rasteriser is vendored as C (plutosvg or nanosvg; ui proposal, open questions).
- **The platforms' own.** SF Symbols, Segoe Fluent Icons and Material Symbols are not used by
  default: no one of them is on every platform, and SF Symbols may be used only on Apple's.
  A program can still use one through its platform's module, under `@target`, with a Lucide
  icon or its own SVG as the shim.

## 10. Testing

- Every pull request builds for every target that can be built on Linux (Windows, Linux,
  Android) and runs `uni check --all-targets`; the `ui` goldens keep running headless on Linux.
- Windows programs run on a Windows runner; Android ones on an emulator on a Linux runner with
  KVM; iOS ones in the simulator on the macOS runner.
- macOS runners are scarce (#30's macOS job twice went unclaimed for lack of capacity), so the
  macOS and iOS jobs should be few and run what only they can, or move to a machine of our own.

## 11. Order

1. **macOS apps, finished**: `--sign`, `--dmg`, `--notarize` (U7 slice 5). Done.
2. **The seams**: `@target`, files named for systems and `os.TARGET` (decision 0024, done), the
   `ui` layer chosen when compiling (done: `ui/host.macos.uni` and `ui/host.uni`), the `assets` folder with `std assets` (done), icon resizing in the packager (done). After this,
   adding a platform touches no program.
3. **Android**: its renderer is the headless one, so it is the cheapest second platform.
   Command-line programs with the NDK first (done); then `uni build --app` for an APK, with its
   manifest, icons at the five densities, signing and assets inside it (done: the program is a
   library for Android's NativeActivity, so the APK has no Java, and the SDK's aapt2, zipalign
   and apksigner put it together); then the `ui` host, a window and touch drawn with Vulkan.
4. **iOS**: the Metal and CoreText code of macOS, with UIKit.
5. **Linux desktop**: Wayland, then X11.
6. **Windows**: the runtime port, command-line programs first, then COM and the `ui` layer.

Windows could come before Android if command-line programs on Windows matter sooner than apps on
phones: its runtime port does not depend on the steps before it.

## 12. Open questions

- TLS where there is no OpenSSL to load: Schannel on Windows, Network.framework on Apple's
  systems, or a vendored library everywhere.
- COM from Uni: through C headers and vtables, or declared in Uni as Objective-C classes are.
- X11: needed from the start, or Wayland only at first (XWayland runs most X11 desktops'
  sessions on Wayland anyway, but not the reverse).
- The MSVC ABI, for linking with libraries built by Visual Studio.
- Asset variants beyond scale: dark-mode images (`logo~dark.png`), languages.
- Whether `uni run --app` should install on a connected phone by default when one is there.
