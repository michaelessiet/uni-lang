# Pilot: a voice agent for your Mac, with a model on your Mac

Say (or type) what you want done, and Pilot does it in the app in front:

1. It reads the front window through the Accessibility API, as an outline of numbered
   elements (`e12 button "Send"`), not a screenshot.
2. A local model, through any server that speaks OpenAI's chat API (LM Studio, oMLX), writes a
   short plan in a line-per-action language: `key cmd+l`, `type e4 "uni lang"`, `key return`,
   `expect "Search"`, `done`.
3. Each line runs as soon as it has streamed in. The model is asked again only when the
   screen doesn't turn out as the plan said (`expect` fails, a target is gone), and then it is
   sent only what changed on the screen, not the whole outline.
4. Anything that sends, deletes, pays, posts or submits waits for your yes, whether or not
   the model remembered to ask (`pilot/guard.uni`).

What makes it quick on a local model:

- **One plan, many actions.** A command is usually one model call.
- **Screen diffs.** A re-plan sends `+ e9 link "Code"`, `- link "Back"` and so on.
- **A prompt that stays cached.** The system prompt never changes and the conversation only
  grows, so the server's prompt cache is reused between calls and follow-ups.
- **A quick model** (optional) tried first, the large one only when it fails.
- **Saved commands.** A command that worked is saved with its steps, by element path rather
  than number, and replayed next time without the model. If a step doesn't fit the screen,
  it falls back to the model. Follow-ups and commands that needed a yes are never saved.
- **Shortcuts with no model at all**: "open Safari", "switch to Mail".

## Files

| | |
|---|---|
| `main.uni` | Options, and the tour on a made-up Mac (what `../31_pilot.out` holds) |
| `pilot/agent.uni` | The loop: plan, run, check, re-plan; saved commands; confirmations |
| `pilot/plan.uni` | The plan language, read line by line as it streams |
| `pilot/screen.uni` | The outline the model reads, and the diff between two looks |
| `pilot/guard.uni` | What needs a yes |
| `pilot/mac.uni` | This Mac: the Accessibility tree, clicks and keys (`std/accessibility`, `std/input`) |
| `pilot/llm.uni` | The model server, streamed (`std/http` server-sent events) |
| `pilot/voice.uni` | `rec` (sox) and whisper.cpp to hear, `say` to speak |
| `pilot/menubar.uni` | The menu bar item and window; the agent on a worker thread |
| `pilot/macros.uni` | Saved commands, in `~/Library/Application Support/Pilot/macros.json` |
| `pilot/setup.uni` | Settings, and `--check` |
| `pilot/demo.uni`, `pilot/talk.uni` | The made-up Mac and model for the tour; the person at the terminal |

## Morning test on your Mac

Nothing here has run on a Mac yet. It compiles and its tests pass on Linux, and its C for
macOS is generated, but the Accessibility, input, voice and menu bar parts are untested.

### 1. Install

```sh
brew install sox whisper-cpp
mkdir -p ~/Models/whisper
curl -L -o ~/Models/whisper/ggml-large-v3-turbo.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin
```

Build uni from this branch (it carries the streaming, Accessibility and input branches too).

### 2. The model server

- **LM Studio**: load your Qwen4 35B-A3B build with a context length of 16k or more, then in
  the Developer tab start the server (it listens at `http://127.0.0.1:1234/v1`). An MLX build
  is usually the faster one on Apple silicon.
- **or oMLX**: start it and set `server = "http://127.0.0.1:8000/v1"` in the settings.
- Thinking is fine: Pilot ignores `<think>` and the reasoning field, but it costs time on every
  command, so turn it off if your server or model lets you.

### 3. Settings and permissions

```sh
uni run examples/31_pilot --check
```

The first run writes `~/Library/Application Support/Pilot/settings.toml`. Set `model` to a name
`--check` lists (empty uses the first), and check `whisper_model`'s path.

System Settings > Privacy & Security:
- **Accessibility**: turn on the terminal you run it from (Terminal, iTerm, Ghostty...), then
  quit and reopen the terminal.
- **Microphone**: the terminal asks the first time `rec` listens; allow it.

Run `--check` again until every line has a ✓.

### 4. Typed commands first

`--dry-run` reads the screen and asks the model, but only prints what it would do:

```sh
uni run examples/31_pilot --dry-run --once "open a new tab"
```

Then for real, with the app named in front. Each prints the model calls and every action:

| App | Commands |
|---|---|
| Safari | `open Safari`, then `search the web for uni lang`, `open the GitHub result`, `go back` |
| Chrome | `open Google Chrome`, `go to github.com`, `open the search box and look for uni-lang` |
| VS Code | `open Visual Studio Code`, `open the command palette and run Format Document`, `open a new terminal` |
| Xcode | `build the project`, `open the file called main.swift` (with a project open) |
| Finder | `open the Downloads folder`, `make a new folder called pilot test`, `sort by date` |
| Mail | `write a new email to me saying hello, and send it`: it must stop and ask before Send. Answer no |

Run the Safari search twice: the second time should say "replaying saved steps" and not ask
the model.

Worth noting for each: whether it did the right thing, how long it took, and how many times
it asked the model. If Chrome or VS Code show only their toolbars in the outline, that's the
web or Electron content not being exposed, which is the thing to report.

### 5. Voice

```sh
uni run examples/31_pilot --listen
```

Press Return, speak, and stop; it records until a second of silence. With
`whisper-server -m ~/Models/whisper/ggml-large-v3-turbo.bin --port 8178` running and
`whisper_server = "http://127.0.0.1:8178"` in the settings, it hears faster.

### 6. Menu bar

```sh
uni run examples/31_pilot --menu-bar
```

A robot icon in the menu bar, and a small window: type a command, or click Talk. Questions show
Yes and No (and are asked out loud when the command was spoken). There's no global hotkey yet:
it comes with the hotkey support still being added to ui.

## Not yet

- A global hotkey, once ui has one.
- A screenshot fallback for apps that draw their content (games, some canvases), once uni can
  call ScreenCaptureKit.
