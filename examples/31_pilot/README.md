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
5. Asked where something is or how to do something, it shows you instead: it circles the
   element, points an arrow at it or writes a note beside it, on a clear window over the
   screen that clicks pass through (`show`, `point`, `note`, `clear`; `pilot/overlay.uni`).
6. It answers out loud with Kokoro, a small natural-sounding voice model run on the Mac by
   mlx-audio, which starts speaking before the whole reply is made; macOS's `say` speaks when
   Kokoro isn't installed.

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
| `pilot/mac.uni` | This Mac: the Accessibility tree, clicks and keys (`std/accessibility`, `std/input`, `std/screen`) |
| `pilot/front.uni` | Which app to read when the one in front doesn't answer Accessibility |
| `pilot/llm.uni` | The model server, streamed (`std/http` server-sent events) |
| `pilot/voice.uni` | `rec` (sox) and whisper.cpp to hear; Kokoro (mlx-audio), or `say`, to speak |
| `pilot/overlay.uni` | The clear, click-through window Pilot draws rings, arrows and notes on (`pilot --overlay`) |
| `pilot/menubar.uni` | The menu bar item, the hotkey and the window; the agent on a worker thread |
| `pilot/macros.uni` | Saved commands, in `~/Library/Application Support/Pilot/macros.json` |
| `pilot/setup.uni` | Settings, and `--check` |
| `pilot/demo.uni`, `pilot/talk.uni` | The made-up Mac and model for the tour; the person at the terminal |

## Morning test on your Mac

Nothing here has run on a Mac yet. It compiles and its tests pass on Linux, and its C for
macOS is generated, but the Accessibility, input, voice, drawing and menu bar parts are
untested, and the window has only been checked by its layout and tests, never seen drawn.

### 0. Before anything else

- **Open LM Studio once by hand.** Its command line tool and its server won't start until it
  has been opened and its first screens are done.
- **Check the Qwen model finished downloading.** It was saving to
  `~/.lmstudio/models/unsloth/Qwen4-35B-A3B-MLX-4bit`. It stopped partway overnight and was
  resumed on the morning of Dec 18. When it's complete, that folder holds about 35 GB:

  ```sh
  du -sh ~/.lmstudio/models/unsloth/Qwen4-35B-A3B-MLX-4bit
  ```

  If it's much smaller, start the download again from LM Studio's Discover tab.

### 1. Install

```sh
brew install sox whisper-cpp
mkdir -p ~/Models/whisper
curl -L -o ~/Models/whisper/ggml-large-v3-turbo.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin
```

For Kokoro's voice (optional: without it, macOS's `say` speaks). It's a Python package; the
model downloads from Hugging Face the first time Pilot speaks:

```sh
python3 -m pip install -U mlx-audio misaki
mlx_audio.tts.generate --model mlx-community/Kokoro-82M-bf16 --voice af_heart --lang_code a \
  --stream --text "Hello, I'm Pilot."
```

If that last line speaks, Pilot will too. For replies that start sooner, keep the model loaded
with `mlx_audio.server --port 8880` and set `kokoro_server = "http://127.0.0.1:8880"` (8880,
not the server's default 8000, which oMLX may be using).

Build uni from this branch (it carries the streaming, Accessibility, input, global keys and screen
branches too).

### 2. The model server

- **LM Studio**: load your Qwen4 35B-A3B build with a context length of 16k or more, then in
  the Developer tab start the server (it listens at `http://127.0.0.1:1234/v1`). An MLX build
  is usually the faster one on Apple silicon.
- **or oMLX**: start it and set `server = "http://127.0.0.1:8000/v1"` in the settings.
- Thinking is fine: Pilot ignores `<think>` and the reasoning field, but it costs time on every
  command, so turn it off if your server or model lets you. LM Studio ignores the request to
  turn it off that comes with each command (`enable_thinking`), so switch it off in LM Studio
  itself, in the model's settings, where your build has the toggle.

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

Run `--check` again until every line has a ✓. Its last line says which voice will speak.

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

Then ask where things are, which should draw on the screen instead of acting: in Safari
`where's the address bar`, in System Settings `where do I turn on Wi-Fi`. A ring, an arrow and
a short note should appear over the window for about six seconds, and clicks should go through
them.

Worth noting for each: whether it did the right thing, how long it took, and how many times
it asked the model. If Chrome or VS Code show only their toolbars in the outline, that's the
web or Electron content not being exposed, which is the thing to report.

Some apps never answer the Accessibility API (Claude Duet is one), or take too long. When the app
in front doesn't answer within 0.7 s, Pilot reads the next app with a window, front to back,
says so (“Claude Duet didn't answer Accessibility, so I'm looking at Safari”), passes over that
app for 30 s, and brings the app it read to the front before it clicks or types there. To try
it, run a dry run with Claude Duet in front and Safari behind it.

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

A robot icon in the menu bar, and Pilot's window. Press ⌥Space in any app (the `hotkey`
setting changes it) and it comes forward and listens. Things to look at:

- **At once**: what you typed or said shows straight away, with grey lines while the model
  thinks, which the steps replace as they run.
- **The Talk button** turns into a progress bar while Pilot works, and back when it's done.
- **Each step** appears as it runs, in plain words ("Click “Send”", "Press ⌘L"), with a
  spinner that becomes a green check.
- **A question** opens under its step and fades the others back; Return is yes, Escape no,
  or say it when the command was spoken.
- **Saved** at the bottom lists the saved commands: click one to run it, or the bin to forget
  it. The pill should glide between Now and Saved.
- **The dot** by Pilot's name breathes only while listening, and stops when the window is
  behind another.

If another app already holds ⌥Space, Pilot says so on the terminal and the menu
item still works; set another `hotkey`.

## How the window was designed

From the two videos you sent, seen only as still frames, and the Impeccable design guides:
Impeccable's own installer couldn't be run here (its site is blocked from this workspace), so
its guides were read from its source on GitHub. What came from them: answer within a few
hundred milliseconds with an echo and placeholders (the Doherty threshold, skeleton handoff);
the button that becomes the progress (button to progress); a question that expands in place
and dims everything else (expand the same element, stage the focus); a pill that glides between
tabs; few choices and large targets (Hick's and Fitts's laws); one colour for the one main
action, and motion only where something changed. Not used: hold-to-confirm (a long press
fires for fingers, not the mouse, in ui today), velocity tilt, the magnetic button and the
squashing toggle, which don't fit a small tool window.

## Not yet

- A screenshot fallback for apps that draw their content (games, some canvases): this branch now
  carries the screen pull request, but Pilot uses it only to list windows, not yet to show the
  model a picture.
- The drawing covers the main screen only.
- Closing the window with ⌘W leaves Pilot in the menu bar, but the hotkey doesn't open the
  window again yet; quit and start it again.
