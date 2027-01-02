# Building and shipping

`uni build` turns a program into one executable. This page covers the options for the
builds you test with and the builds you ship: sanitizers, profiling, static executables,
other machines, stripped and reproducible builds, the `[build]` table of `uni.toml`, macOS
and Android apps, and running a program on a phone, a simulator or an emulator
([`uni run:ios`, `uni run:android`](#phones-simulators-and-emulators)).

| Option | Does | Commands |
|---|---|---|
| `--release` | Optimise, without the debug checks but for bounds, `shared mut`, division by zero and `!` on `None` | `build`, `run` |
| `--checked` | With `--release`: optimise and keep every debug check | `build`, `run` |
| `--sanitize=LIST` | Build with the C compiler's sanitizers: `address`, `undefined`, `thread`, `leak` | `build`, `run`, `test` |
| `--profile`, `-p` | A release build that profilers can read ([Profiling](profiling.md)) | `build`, `run` |
| `--static` | An executable that needs no shared libraries (Linux) | `build` |
| `--target TRIPLE` | An executable for another machine | `build` |
| `--strip` | Leave the symbols out | `build` |
| `--cpu native` | Use every instruction this machine's processor has | `build` |
| `-g` | Debug information for lldb and gdb | `build` |
| `--emit-c` | Write the generated C instead of building | `build` |
| `--app` | A macOS application bundle ([below](#macos-apps)), with `--target android` an APK ([below](#android-apps)), or with iOS's simulator an iOS app ([iOS](#ios)) | `build` |

A release build says where it put the executable and how large it is, on a terminal and
through a pipe alike:

```
$ uni build --release --static server.uni -o dist/server
built dist/server (release, static, 588 KB)
```

## Sanitizers

The C compiler's sanitizers find what Uni's own checks cannot see: memory misused inside
`unsafe` blocks and C libraries, and data races between threads.

```
uni run --sanitize=address,undefined app.uni     # use after free, overflows, leaks, undefined behaviour
uni test --sanitize=address,undefined            # the tests, the same way
uni run --sanitize=thread server.uni             # data races
uni build --sanitize=address app.uni -o app-asan # an executable to run elsewhere on this machine
```

```uni
fn main() {
    unsafe {
        const p = alloc<i64>(4)
        free(p)
        print(p[0])
    }
}
```

```
$ uni run --sanitize=address uaf.uni
==6381==ERROR: AddressSanitizer: heap-use-after-free on address 0x503000000040 ...
READ of size 8 at 0x503000000040 thread T0
    #0 0x560d5054822a in fn_main /home/ana/uaf.uni:5
```

- `address` (AddressSanitizer) includes the leak checker on Linux; `leak` is the leak
  checker alone. `thread` cannot be combined with either.
- Reports name Uni lines: a sanitized build carries the same line information as `-g`.
- `uni run` and `uni test` stop the program at the first report (`halt_on_error=1` in
  `ASAN_OPTIONS`, `UBSAN_OPTIONS` and `TSAN_OPTIONS`). Options you set in those variables
  yourself are added after, so they win.
- The C compiler is chosen for you: `UNI_CC` if set, otherwise the first of clang and gcc
  that can build and run a program with the sanitizers. Some systems install clang without
  its sanitizer libraries (on Debian and Ubuntu they are in `libclang-rt-N-dev`); then gcc
  is used, and if neither can, the error names the library each one lacks.
- A sanitized build cannot also be `--static` or `--target`.

## Static executables

`uni build --static` makes an executable that runs on any Linux of the same processor,
whatever its C library: copy it into a `FROM scratch` container or onto a bare server.

- With **musl** installed (`musl-gcc`, from the `musl-tools` package on Debian and Ubuntu,
  or `zig`), the program is linked against musl. This is the build to ship.
- Without it, the program is linked statically against **glibc**, with a warning. Such an
  executable still needs the system's glibc to look up host names, and may not run on a
  Linux with another glibc.
- macOS has no fully static executables, so `--static` is refused there.

A static executable cannot load shared libraries, and the standard library loads three
with `dlopen`: OpenSSL for TLS (`net`, `http`, and the database clients' TLS), libsqlite3
for `sqlite`, and zlib for `compress` (and `http`'s gzip). Uni does not refuse to build
such a program, since many use those modules without the part that needs the library (an
HTTP server behind a proxy that does TLS, for example). Instead:

- the build warns, naming what the imported modules would load:
  `warning: a static executable cannot load shared libraries, so TLS (OpenSSL) and compression (zlib) will give an error if the program uses them`;
- when the program does use one, the operation returns an `Err` that says so: `TLS needs
  OpenSSL, which a static executable cannot load; build the program without --static to
  use TLS`.

## Other machines

`uni build --target TRIPLE` builds for another processor or system. The triples are the
usual ones; `unknown`, `pc` and `apple` may be left out.

| Triple | Executable |
|---|---|
| `x86_64-linux-gnu`, `aarch64-linux-gnu`, `riscv64-linux-gnu` | Linux with glibc |
| `x86_64-linux-musl`, `aarch64-linux-musl` | Linux, static, with musl (`--static` is implied) |
| `x86_64-apple-darwin`, `aarch64-apple-darwin` | macOS |
| `aarch64-linux-android`, `x86_64-linux-android`, or `android` for the first | Android 10 and later; an API level after `android` asks for a later one (`aarch64-linux-android31`) |
| `aarch64-apple-ios`, or `ios` | iPhones and iPads, iOS 16 and later ([iOS](#ios)) |
| `aarch64-apple-ios-sim`, `x86_64-apple-ios-sim` | The iOS simulator on an Apple silicon or Intel Mac, iOS 16 and later |

The C compiler is found in this order:

1. `UNI_CC`, used as it is: set it to a cross compiler with its own flags in `UNI_CFLAGS`.
2. `zig cc -target ...`, when `zig` is installed. Zig brings the C library of every target
   above, so nothing else is needed.
3. `clang --target=TRIPLE --sysroot=$UNI_SYSROOT`, when `UNI_SYSROOT` names the target's
   system root (its `usr/include` and `usr/lib`), linking with `lld` when it is installed.
4. `musl-gcc`, for musl on this machine's processor.
5. A cross gcc named after the triple: `aarch64-linux-gnu-gcc` (the
   `gcc-aarch64-linux-gnu` package on Debian and Ubuntu), `aarch64-linux-musl-gcc`.

Before the program is compiled, the chosen compiler builds a small C program; if that
fails, the error names the compiler and what it lacks. With no compiler at all:

```
$ uni build --target riscv64-linux-gnu app.uni
uni: no C compiler for riscv64-linux-gnu was found: install zig, which brings the C libraries
of every target, or install a cross compiler named `riscv64-linux-gnu-gcc` (the
gcc-riscv64-linux-gnu package on Debian and Ubuntu), or set UNI_SYSROOT to the target's
system root for clang, or set UNI_CC to a C compiler for it
```

A program for another machine can be tried here with qemu:

```
uni build --release --target aarch64-linux-gnu app.uni
qemu-aarch64 -L /usr/aarch64-linux-gnu ./app
```

### Android

`uni build --target android app.uni` builds a command-line program for Android phones and
tablets (aarch64) with the Android NDK's clang; `x86_64-linux-android` is for the emulator
and Chromebooks. The NDK is found as Android's own tools find it: `ANDROID_NDK_HOME`,
`ANDROID_NDK_ROOT` or `ANDROID_NDK`, else the newest NDK of the Android SDK (`ANDROID_HOME`,
`ANDROID_SDK_ROOT`, or Android Studio's `~/Library/Android/sdk` and `~/Android/Sdk`). Android
Studio installs one from its SDK Manager (SDK Tools, NDK); it can also be downloaded from
developer.android.com/ndk.

The oldest Android is 10 (API level 29), the first that requires Vulkan 1.1 of 64-bit
devices, which apps' windows will draw with. The program is the same as on Linux, with
`@target(android)` and `os.TARGET == "android"` for what differs. It can be tried on a phone
with `adb`:

```
uni build --release --target android app.uni
adb push app /data/local/tmp/ && adb shell /data/local/tmp/app
```

A `--static` build runs on Linux too, natively for x86_64 and under `qemu-aarch64` for
aarch64, which is how the tests run it. Give qemu a phone's processor, `qemu-aarch64 -cpu
cortex-a76 ./app`: with its default, which has every newer instruction, Android's C library
chooses ones qemu emulates slowly. `uni build --app --target android` puts a program in an
APK, with an icon, that a phone installs ([Android apps](#android-apps)). Android does not let programs load its own OpenSSL and SQLite,
so `sqlite` does not work there yet, and TLS (`net`, `http` over https) only for clients in an app,
through Java's ([net](../std/net.md#tls)); zlib does.

### iOS

`uni build --target aarch64-apple-ios app.uni` builds a command-line program for iPhones
and iPads, and `--target aarch64-apple-ios-sim` one for the simulator on an Apple silicon
Mac (`x86_64-apple-ios-sim` on an Intel one). `arm64` may be written for `aarch64`, and
`-simulator` for `-sim`. It needs a Mac with Xcode: the C compiler is Xcode's clang for the
target's SDK (`xcrun --sdk iphoneos --find clang`, or `iphonesimulator`), with the SDK's
headers and libraries (`-isysroot`, from `xcrun --show-sdk-path`) and `-target
arm64-apple-ios16.0` (`...-simulator`), so the program runs on iOS 16 and later
(docs/proposals/platforms.md, decision 0023). Elsewhere, and on a Mac with only the Command
Line Tools, which have no iOS SDK, the build says it needs Xcode. tvOS, watchOS, visionOS
and Mac Catalyst are refused.

The program is built for the system `ios`: `@target(ios)`, files named `*.ios.uni` and
`os.TARGET == "ios"` are for what differs. iOS lets a program load no library of its own
and start no other process, so on iOS:

- zlib (`compress`, `http`'s gzip) and SQLite (`sqlite`) are the SDK's, linked into every
  program (`-lz -lsqlite3`) rather than loaded when first used, and work as on macOS;
- `process` returns an `Err`: `cannot run "sh": iOS does not let programs start processes`;
- a TLS client (`net`'s TLS, `http` over https, the database clients) uses Network.framework,
  as on macOS ([net](../std/net.md#tls)); a TLS server (`net.listen_tls`) returns an `Err`, since
  it needs OpenSSL, which iOS does not have;
- the program's files are in its container: `os.home()` is it, and `os.caches()` and
  `os.documents()` are `Library/Caches` and `Documents` in it;
- `watch` uses FSEvents, which the simulator has (it runs on the Mac's kernel) and a device
  does not: there `watch.open` returns an `Err`;
- `ui.run` runs UIKit's loop and does not return, as an iOS app's end is the system's: the
  window is the scene's, drawn with Metal as on macOS, and takes touches, the keyboard's text
  with its corrections, predictions, dictation and input methods (`UITextInput`), the safe area and
  dark mode (`host.ios.uni`). It needs an app bundle, which `uni build --app` makes for the simulator (below).

A simulator build runs on a booted simulator with `simctl` (`xcrun simctl list devices` names
the ones installed):

```
uni build --target aarch64-apple-ios-sim app.uni
xcrun simctl boot "iPhone 16"
xcrun simctl spawn booted ./app
```

A program that calls `ui.run` runs as an app, not under `simctl spawn`. `uni build --app
--target aarch64-apple-ios-sim` puts it in one, `NAME.app` from `uni.toml`'s `[app]` as for
macOS ([below](#macos-apps)): the executable and an `Info.plist` beside it (an iOS bundle is
flat), signed ad hoc. The `Info.plist` names the bundle, its version and the scene UIKit makes,
asks for iOS 16, a launch screen and every orientation, and sets
`CADisableMinimumFrameDurationOnPhone`, without which an iPhone's ProMotion screen gives an app
at most 60 frames a second. The app's `icon` is put in at the sizes iPhones and iPads show it at
(a square PNG, at least 180 pixels, best 1024), and `info` under `[app.ios]` adds keys to the
`Info.plist`, as it does for macOS. iOS ends an app that asks for the camera or Face ID without
saying why:

```toml
[app.ios]
info = { NSCameraUsageDescription = "To read the code on your Mac", NSFaceIDUsageDescription = "To check that it is you" }
privacy = "PrivacyInfo.xcprivacy"
```

`privacy` names the app's [privacy manifest](https://developer.apple.com/documentation/bundleresources/privacy-manifest-files),
a property list that says what the app collects and why it uses the calls Apple asks a reason
for. It goes in the bundle as `PrivacyInfo.xcprivacy`. The App Store refuses a program that uses
such a call and has none, and looking at a file's size or date is one.

A Mac with Xcode also puts the icon in an asset catalogue, `Assets.car`, which the App Store
asks for. iOS rounds the icon's corners itself and shows transparent parts black, so give it a
square that is opaque to its corners; `uni` says so when it is not.

Then:

```
uni build --app --target aarch64-apple-ios-sim
xcrun simctl install booted List.app
xcrun simctl launch booted <bundle id>
```

`uni run:ios` does all of that for you, and for an iPhone or iPad too: it finds the device,
builds the app, signs it, installs it and opens it ([below](#phones-simulators-and-emulators)).
`uni build --app` refuses a device target, since an app for a phone is signed for that phone.

**What is supported.** The runtime is written for POSIX systems and has code for Linux,
macOS, iOS and Android, on 64-bit processors. Windows (`x86_64-windows-gnu`, `-msvc`),
32-bit processors and the BSDs are refused with a message saying so, rather than with errors
from the C compiler. On Windows, build for Linux and run the program under WSL.

| Target | Checked |
|---|---|
| Linux x86_64 (glibc, musl, static) | Built and run in the tests |
| Linux aarch64 (glibc) | Built with `aarch64-linux-gnu-gcc` and run under qemu in the tests, where installed |
| Linux riscv64, aarch64 musl | Should work with zig or a cross gcc; not run in the tests |
| macOS x86_64 and aarch64 | Built natively in CI; cross builds from Linux need zig or a macOS SDK as `UNI_SYSROOT`, and are not tested |
| Android aarch64 and x86_64 | Built with the NDK in CI; static builds run on Linux in the tests (aarch64 under qemu). The examples and regression programs give the same output as on Linux, apart from TLS, SQLite and zlib, which a static build cannot load |
| iOS aarch64, and the simulator on aarch64 and x86_64 | Built with Xcode on a Mac by the tests, which run them on a simulator when `UNI_IOS_SIMULATOR` names a booted one (`booted`); not yet in CI. The compiler's choices are unit-tested on any machine |

`--sanitize` cannot be combined with `--target`; `uni run` and `uni test` do not take
`--target`, since what they build runs on this machine.

## Stripped and reproducible builds

`--strip` leaves the symbol table out (`-s`), which makes the executable smaller and
leaves panics' messages as they are: Uni's messages carry their source positions without
symbols.

A release build is **reproducible**: the same source, options and C compiler give the same
bytes, from any folder and on any day. Nothing in it names the machine it was built on:

- no time is embedded;
- the folder the build ran in becomes `.` in debug information and `#line` paths
  (`-ffile-prefix-map`), and the compiler's scratch folder too, so `--profile` and
  `--release -g` builds are reproducible as well;
- the source paths that panics print are the ones given on the command line, and an
  absolute path inside the current folder is made relative to it.

Debug builds keep full paths, so debuggers find the files from anywhere. On macOS a
`--profile` or `-g` build is not byte for byte the same twice: Apple's linker records the
temporary folder of the object files that `dsymutil` reads. Plain release builds are.

## Defaults in `uni.toml`

A project can give `uni build` its options in a `[build]` table:

```toml
[package]
name = "server"
version = "1.0.0"

[build]
release = true
static = true
strip = true
# target = "aarch64-linux-gnu"
# sanitize = "address,undefined"
# profile = true
# checked = true
# cpu = "native"
```

`uni build` in the project (or on a file in it) uses them; options on the command line add
to them, and its `--target` and `--sanitize` replace the table's. `uni run` and `uni test`
do not read the table.

## macOS apps

`uni build --app` builds the program into a macOS application bundle, which the Finder opens
and the Dock keeps. The `[app]` table of `uni.toml` describes it; every setting has a default:

```toml
[package]
name = "activity"
version = "1.2.0"

[app]
name = "Activity"                   # the app's name: by default [package] name, or the folder's
id = "dev.example.activity"         # by default dev.uni.NAME: its letters and digits, in lower case
version = "1.2.0"                   # by default [package] version, or 0.1.0
icon = "icon.png"                   # a square PNG, best 1024 by 1024
args = ["--window"]                 # the arguments when it is opened with none
```

```
$ uni build --release --app
built Activity.app (release, 1.8 MB)
```

The bundle is `NAME.app` (`-o PATH.app` puts it elsewhere) and holds:

| Path | Holds |
|---|---|
| `Contents/MacOS/NAME` | The executable, the program itself |
| `Contents/Info.plist` | The name, the id (as `CFBundleIdentifier`) and the version |
| `Contents/PkgInfo` | `APPL????` |
| `Contents/Resources/AppIcon.icns` | The icon at each size macOS shows it, 16 to 1024 pixels |

The icon is one PNG, square, of any colour type. `uni build --app` makes each size macOS shows
from it, as Xcode's asset catalogue does: 16, 32, 64, 128, 256, 512 and 1024 pixels, resized
with the Mitchell–Netravali filter, its transparent pixels kept from darkening the edges they
meet. The image itself is used at its own size. A smaller image gives the sizes up to its own,
with a warning, since macOS then scales it up for the Finder's and the Dock's large icons. An
icon that is not a PNG, or not square, is an error before anything is built.

`id` is two or more parts with dots, each of letters and digits starting with a letter: what
both Apple's bundle identifiers and Android's application IDs accept, so that one id will serve
every platform.

`uni run` and `uni run --watch` start a program on macOS by a link named after its app (the
`[app]` name, or else the folder's or file's), so that the menu bar, the Dock and
Activity Monitor show that name rather than the hash the build cache keeps it under.

The Finder and the Dock open an app with no arguments; `args` are what the program gets then,
in `os.args()` after its name, so no launcher script is needed. Started from a terminal with
arguments of its own, `Activity.app/Contents/MacOS/Activity --tour`, it gets those instead.

`Contents/MacOS` holds the executable alone: building again after the name changed removes the
old one. macOS file names ignore case, so a second file there whose name differed only in case
would be the same file. `--app` needs a macOS target: a Mac, or `--target aarch64-apple-darwin`
elsewhere; with an Android target it makes an APK ([below](#android-apps)), and with iOS's
simulator an iOS app ([above](#ios)). With `-g` the debug information is `NAME.app.dSYM`, beside the bundle.

### Signing, disk images and notarizing

On a Mac, `uni build --app` signs the bundle with `codesign`: ad-hoc unless an identity is
given, which is enough to run it on this Mac. To give it to other people, sign it with a
Developer ID certificate from your Apple Developer account, put it in a disk image and have
Apple notarize it, so that it opens without a warning:

```
$ uni build --release --app --sign "Developer ID Application: Jane Doe (AB12CD34EF)" --dmg --notarize
✓ Built Activity.app in 6.1s (release, 1.8 MB)
✓ Signed Activity.app (as Developer ID Application: Jane Doe (AB12CD34EF), hardened runtime)
✓ Made Activity.dmg (912 KB)
  Notarizing: sending Activity.dmg to Apple and waiting, usually a few minutes
✓ Notarized and stapled Activity.dmg
```

| Option | Does |
|---|---|
| `--sign IDENTITY` | Signs with this certificate from the keychain (`security find-identity -v -p codesigning` lists them); `-` is ad-hoc |
| `--dmg` | Makes `NAME.dmg` beside the bundle: the app and a link to Applications to drag it to, signed with the identity too |
| `--notarize` | Sends the disk image (or a zip of the bundle) to Apple with `notarytool`, waits for the answer, and staples the ticket to the bundle and the disk image |

Their defaults go in an `[app.macos]` table:

```toml
[app.macos]
sign = "Developer ID Application: Jane Doe (AB12CD34EF)"   # by default ad-hoc, "-"
entitlements = "macos.entitlements"   # a property list of the entitlements the app asks for
hardened_runtime = true               # by default on when there is an identity
notary_profile = "uni-notary"         # notarytool's credentials, for --notarize
minimum = "14.0"                      # the oldest macOS it opens on: LSMinimumSystemVersion
info = { NSMicrophoneUsageDescription = "To take voice notes" }   # more Info.plist keys
url_schemes = ["activity"]            # links the app opens: activity://…
document_types = [                    # files the app opens
    { name = "Markdown", extensions = ["md", "markdown"], role = "Editor" },
    { name = "Activity Log", types = ["dev.example.activity.log"], role = "Viewer", rank = "Owner" },
]
```

`url_schemes` and `document_types` say what the system opens with the app, which a `ui`
program is given in `Window(on_open_urls:)` ([The system's
services](../std/ui.md#the-systems-services)):

- `url_schemes` are the schemes of the links it opens, `activity` for `activity://open/42`,
  as `CFBundleURLTypes` (named by the app's `id`). A scheme is a letter, then letters, digits,
  `+`, `-` and `.`, and is written in lower case.
- `document_types` are the kinds of file it opens, as `CFBundleDocumentTypes`: the Finder
  offers the app in Open With for them, and opens them with it when it is their default.
  Each has a `name`, the kind the Finder shows, and says which files with `extensions`
  (without the dot) or with `types`, their uniform type identifiers
  (`net.daringfireball.markdown`), which macOS goes by instead of the extensions when there
  are any. `role` is what the app does with them, `Editor` (the default), `Viewer`, `Shell`
  or `None`, and `rank` how it ranks among the apps that open them: `Owner` (the app made
  them), `Default`, `Alternate` or `None`.

`info` cannot also set `CFBundleURLTypes` or `CFBundleDocumentTypes` when these give them.
macOS learns them when it registers the app, which it does when the Finder first sees it in
a folder or it is first opened.

With an identity the bundle gets the hardened runtime and a secure timestamp, which notarizing
requires. Under the hardened runtime macOS loads only libraries signed by Apple or by the app's
own team, so a program whose standard library modules load OpenSSL, zlib or SQLite from
Homebrew gets a warning when it is built: ship them in the app, or allow them with the
`com.apple.security.cs.disable-library-validation` entitlement.

`notarytool` needs credentials for your Apple account. Store them once in the keychain and give
the profile's name as `notary_profile` or `UNI_NOTARY_PROFILE`:

```
xcrun notarytool store-credentials uni-notary --apple-id you@example.com --team-id AB12CD34EF
```

On a CI machine an App Store Connect API key does instead: `UNI_NOTARY_KEY` names its `.p8`
file, with `UNI_NOTARY_KEY_ID` and `UNI_NOTARY_ISSUER`. When Apple refuses the app, the error
gives the `xcrun notarytool log` command that shows why.

Signing, disk images and notarizing need a Mac: `codesign`, `hdiutil` and `notarytool` come with
Xcode's command-line tools. A bundle built elsewhere with `--target aarch64-apple-darwin` is
left unsigned, with a warning. Notarizing is refused before anything is built when it cannot
work: with an ad-hoc signature, without the hardened runtime, or without credentials.

## Android apps

`uni build --app --target android` builds the program into an APK, which a phone installs and
shows among its apps, from the same `[app]` table, with an `[app.android]` table for what only
Android has:

```toml
[app]
name = "Notes"
id = "dev.example.notes"            # Android's application ID
version = "1.2.3"
icon = "icon.png"                   # a square PNG, best 192 by 192 or larger
args = ["--greet"]                  # the arguments the program always gets

[app.android]
permissions = ["INTERNET"]          # short for android.permission.INTERNET
version_code = 7                    # by default from version: 1.2.3 is 1002003
icon_foreground = "icon-fg.png"     # an adaptive icon: its foreground, best 432 by 432,
icon_background = "#1E1E2E"         # and its background colour
keystore = "android/release.jks"    # by default the debug key
key_alias = "upload"
code = "android/classes.dex"        # Java of the app's own, compiled (below)
backup = false                      # by default Android may copy the app's files to a backup
```

```
$ uni build --release --app --target android
made Notes.apk for Android 10 and later on arm64-v8a, signed with the debug key (612 KB)
$ adb install Notes.apk
$ adb shell am start -n dev.example.notes/android.app.NativeActivity
$ adb logcat -s Notes
```

`uni run:android` does those steps for you, on a phone or an emulator it finds or starts
([below](#phones-simulators-and-emulators)).

`--target android` is for phones and tablets (aarch64); `--target x86_64-linux-android` is
for the emulator on an x86_64 machine, and an API level after `android` raises the oldest
Android the app installs on, as `--target aarch64-linux-android31` for Android 12.

**How it runs.** The APK holds no Java but the app's own (below): the program is a library, `lib/arm64-v8a/libmain.so`,
for Android's own NativeActivity, which loads it when the app opens. The program's `main` runs
on a thread of its own, with its name and the `[app]` arguments in `os.args()`, in the app's own
folder (which is also `HOME`), so files it writes stay with the app, and `TMPDIR` is the app's
cache folder (Android has no `/tmp`). What it prints goes to the device's log under the app's
name, a line at a time, standard output as information and standard error as warnings, in
the order the program wrote them; `adb logcat -s Notes` shows it, a panic's message included. When the program ends, by `main`
returning, a panic or `os.exit`, the app closes and its process ends with it. Back closes the
app while the program is still running, and sends the program `SIGTERM`, as closing a terminal
does: a program that listens for `signal.Terminate` can finish what it is doing first, and
one that does not ends there. The app goes on running when the screen turns or a setting such
as the font size or dark mode changes.

A program with [`ui`](../std/ui.md#on-android) draws in the app's window and hears its touches and
keys; Back is then its own, and leaves the app when nothing in it takes it. Any other program's
app shows a black window while it runs, and answers touch so that Android does not find it not
responding. An app has no environment of a shell's: `adb shell setprop debug.uni.env
UNI_UI_TRACE=1,UNI_UI_FPS=1` gives variables to the next Uni app opened, until the phone restarts
or it is set to an empty text again.

| In the APK | Holds |
|---|---|
| `AndroidManifest.xml` | The id, the versions, the permissions, the label and the activity |
| `lib/ABI/libmain.so` | The program, uncompressed and on a 16 KB boundary, so Android maps it from the APK |
| `assets/` | The [assets folder](../std/assets.md), which `std assets` and `ui.asset` read through Android's `AAssetManager` |
| `classes.dex` | The app's own Java, with `code` |
| `res/` | The name and the icon |

**The icon** is made at Android's five densities, 48 to 192 pixels, from the `[app]` icon, with
a warning when it is smaller than 192. Every Android from 8 shows icons in a shape of its
launcher's choosing, and draws an icon that is not adaptive smaller, on white, inside that shape;
`icon_foreground` and `icon_background` give an adaptive icon instead, whose foreground is 108
by 108 density-independent pixels, of which the middle 72 are always shown and the middle 66 are
safe from the shape.

**Java of the app's own.** Much of Android is only there for Java: keys in the phone's Keystore, the
prompt for a fingerprint, the page to choose a photo. `code` names a `.dex` file, the app's own
classes as the SDK's `d8` compiles them, which goes in the APK as `classes.dex`; `uni` runs no Java
compiler. The app's C ([native code](native-code.md)) calls it through JNI, from the activity:

```c
#include <android/native_activity.h>

ANativeActivity *uni_android_app(void);   /* uni's: the activity showing now, or NULL */

/* A class of the app's, which the activity's class loader knows. */
static jclass app_class(JNIEnv *env, jobject activity, const char *name) {
    jclass c = (*env)->GetObjectClass(env, activity);
    jobject loader = (*env)->CallObjectMethod(env, activity, (*env)->GetMethodID(env, c, "getClassLoader", "()Ljava/lang/ClassLoader;"));
    jclass l = (*env)->GetObjectClass(env, loader);
    return (*env)->CallObjectMethod(env, loader, (*env)->GetMethodID(env, l, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;"), (*env)->NewStringUTF(env, name));
}
```

A thread of the program's first attaches itself to Java's machine, `activity->vm`, and detaches
itself before it ends. What an activity is told, such as a photo that was chosen, a `Fragment` of
the app's own can be told too.

**Signing.** An APK must be signed to install. Without a keystore it is signed with the debug
key, the one Android Studio uses, made the first time in `~/.android/debug.keystore`
(`ANDROID_USER_HOME` moves it); such an APK installs on any device for testing, but Google Play
does not take it. For a release, give a keystore (`keytool -genkeypair -keystore release.jks
-alias upload -keyalg RSA -keysize 2048 -validity 10000` makes one) and its password in
`UNI_ANDROID_KEYSTORE_PASSWORD`, and the key's own in `UNI_ANDROID_KEY_PASSWORD` if it has a
different one: passwords are never read from `uni.toml`. The signature is APK Signature Scheme
v3.

**What it needs.** The NDK, as for command-line programs ([Android](#android)); the SDK's build
tools (`aapt2`, `zipalign`, `apksigner`) and a platform, the newest of each being used and the
platform giving the app's target API level; and Java, for `apksigner`. Build tools 35 or later
put the library on a 16 KB page boundary; older ones align it to 4 KB, which phones with 16 KB
pages cannot load, and `uni` warns when only those are there. Android Studio brings
all of them: its SDK Manager installs the NDK, build tools and platforms, and `uni` finds
the Java it comes with. The SDK is found through `ANDROID_HOME` or `ANDROID_SDK_ROOT`, the
SDK the NDK is in, or Android Studio's folder.

In CI the tests check each APK with the SDK's own tools (`aapt2 dump badging`, `apksigner
verify`, `zipalign -c`), and install and open them on an emulator of Android 10: reading what
the program printed from the log, touching the app, pressing Back, and having a program panic.
With a device or emulator attached, `UNI_ANDROID_DEVICE=1 cargo test --release --test build
on_a_device -- --test-threads 1` does the same there.

## Phones, simulators and emulators

`uni run:ios` and `uni run:android` run a project as an app on a phone, a simulator or an
emulator, finding it for you, as Expo's `run:ios` does; `uni dev:ios` and `uni dev:android` build
and open it again each time a file changes:

```
$ uni dev:ios
Which device?
  1) Ana's iPhone (iOS 27.2.1)
  2) iPhone 17 Pro (iOS 26.5 simulator)
1-2 [1]: 2
✓ Built Hello.app in 315ms (debug, aarch64-apple-ios-sim, 11.0 MB)
✓ Installed on iPhone 17 Pro (iOS 26.5 simulator) in 208ms
✓ Opened Hello on iPhone 17 Pro (iOS 26.5 simulator)
… watching for changes; ^C to stop
hello from uni on ios
↻ main.uni changed; building again
✓ Built Hello.app in 305ms (debug, aarch64-apple-ios-sim, 11.0 MB)
...
```

| Command | Does |
|---|---|
| `uni run:ios [FILE] [ARGS...]` | Builds, installs and opens the app on an iPhone, iPad or iOS simulator, and shows what it prints until it ends or ^C |
| `uni run:android [FILE]` | The same on an Android phone, tablet or emulator |
| `uni dev:ios`, `uni dev:android` | The same, and again whenever a file of the program, `uni.toml` or an asset changes |
| `uni devices` | Lists the phones, simulators and emulators there are, and which are running (`--ios`, `--android`) |

`uni run --ios`, `uni run --android` and `uni run --watch --ios` are the same commands. FILE is
by default the project in this folder; ARGS go to an iOS app as its arguments (an Android app
takes those of `args` under `[app]`). `--device NAME` (or `-d`) picks a device by its name, a
part of it, or its id as `uni devices` shows it, and `--release` builds as `uni build --release`
does. The app is described by `uni.toml`'s `[app]` table, as for `uni build --app`, and is built
in Uni's cache (`~/.uni/cache/run`), so the project folder is left as it was.

**Which device.** A device that is running (a connected phone, a booted simulator, a started
emulator) is used when it is the only one. When several are, `uni` asks which, or, through a
pipe, takes the first, a phone before a simulator. When none is, it starts one: the newest iPhone
simulator, or the first Android emulator (an AVD of Android Studio's Device Manager), and waits
until it has booted. A simulator's window is brought forward, and an emulator is left running
after `uni` ends, for the next run.

The devices come from the platforms' own tools: `xcrun simctl` for simulators, `xcrun devicectl`
for iPhones and iPads (Xcode 15 or later), and `adb` and `emulator` from the Android SDK, found
through `ANDROID_HOME`, `ANDROID_SDK_ROOT` or Android Studio's folder. A phone that cannot run
apps yet is listed with the reason: an iPhone without Developer Mode (Settings, Privacy &
Security), or not paired with this Mac, or an Android phone that has not allowed USB debugging
from this computer.

**What is printed.** On iOS the app's standard output and error come through `simctl launch
--console-pty` or `devicectl device process launch --console`, a line at a time; ^C ends the app
with `uni`. On Android they come from the device's log, where the app writes them under its name
([Android apps](#android-apps)), until its process ends; ^C ends `uni`, and the app goes on
running.

### Signing for an iPhone

A phone runs an app only when it is signed with a development certificate and a provisioning
profile that names the app's id and the phone. `uni run:ios` does what Xcode's automatic signing
does, so that signing in to Xcode once (Settings, Accounts) is all the setup there is:

1. It finds the Apple Development certificates in the keychain, and the team of each.
2. It looks for a profile Xcode has already downloaded that fits: the app's id (exactly, or by a
   wildcard such as `TEAM.dev.example.*`), the phone, a certificate in the keychain, not expired.
3. When there is none, it has Xcode make one. A project of one empty app with the id and the team
   is built with `xcodebuild -allowProvisioningUpdates -allowProvisioningDeviceRegistration`,
   which registers the id and the phone with the team and downloads the profile, as Xcode's
   "Fix" button does. This takes about ten seconds, once; the project is kept in
   `~/.uni/cache/ios-signing`, and later runs find its profile in step 2.
4. It puts the profile in the app and signs it with `codesign`, the profile's certificate and
   its entitlements.

With certificates of several teams in the keychain, it asks which team signs the app; `team`
under `[app.ios]`, or `UNI_IOS_TEAM`, names it instead:

```toml
[app]
id = "dev.example.notes"

[app.ios]
team = "AB12CD34EF"     # Xcode's Settings, Accounts, shows your teams' ids
```

Apple lets one team at a time register an app id, so the default id, `dev.uni.NAME`, which every
Uni project of that name has, is made the team's own for a phone: `dev.uni.NAME.ab12cd34ef`, with
a note saying so. Give the app an `id` of your own to use it everywhere. A free (personal) team
may register 10 app ids in 7 days, and its profiles last 7 days; `uni` makes a new one when one
has expired. When Xcode cannot make a profile, the error gives Xcode's own words and what to do:
sign in to the team's account, choose another id, or turn on Developer Mode.

## Metal shaders

A program that draws with `ui` on macOS or iOS (a device or the simulator) holds its GPU
shaders compiled: `uni build` compiles them with Xcode's `metal` and `metallib` tools (through
`xcrun`, with the SDK of the target: `macosx`, `iphoneos` or `iphonesimulator`, and its oldest
system: macOS 11, iOS 16) into a Metal library, whose
bytes are linked into the program, and a GPU device loads it when it opens instead of
compiling the shaders' source. The library is kept in the build cache under a hash of the
shaders and the platform, so it is compiled once for each (in about a tenth of a second) and
later builds reuse it. It makes the first frame quicker when the system has not compiled the
shaders before: about 120 ms rather than 760 on an Apple M5 Max, and more on a phone, where an
app's first launch after it is installed always finds the shader cache cold. A release build
that holds the library leaves the shaders' source out of the program.

Since Xcode 26 the Metal toolchain is a download of its own, which needs no password:

```
xcodebuild -downloadComponent MetalToolchain
```

Without it, or when building for Apple's systems on another, the build goes on, and the
program compiles each shader from its source when it first needs it; a release build says so in
a warning. `UNI_BUILD_LOG=1` says which:

```
build: compiled the shaders into a Metal library of 87029 bytes in 111ms
build: the shaders are compiled when the program runs: `xcrun metal`: xcrun: error: unable to find utility "metal", not a developer tool or in PATH
```

`UNI_GPU_METALLIB=0` makes a debug program that holds the library compile the shaders all the
same (a release build has no source to compile).

## Reading the C

`uni build --emit-c FILE` writes the generated C to `FILE.c` (`-o PATH` names it, `-o -`
prints it) and builds nothing. It takes `--release`, `--checked` and `-g` (with `-g` the C
carries `#line` marks that name the Uni lines). The C is the same for every machine of one
system; for another system, `--target` names it, since its
[`@target`](../../SPEC.md#122-code-for-some-systems) declarations are others.
