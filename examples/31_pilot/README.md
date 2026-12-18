# Pilot: a voice agent for your Mac, with a model on your Mac

Say (or type) what you want done, and Pilot does it in the app in front:

1. It reads the front window through the Accessibility API, as an outline of numbered
   elements (`e12 button "Send"`), not a screenshot.
2. A local model, through Pilot's own MLX server or any server that speaks OpenAI's chat API
   (LM Studio, oMLX, Splash), writes a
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
6. It hears and answers like a phone call. Its voice runs inside Pilot, on sherpa-onnx, with
   its models loaded: it shows your words as you say them, notices when you've finished, hears
   the whole command with a careful model that is told the names of your apps and of what's on
   the screen, and answers with Kokoro, a natural voice, from the first sentence. You can talk
   over it to stop it.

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
| `pilot/voice.uni`, `pilot/speech.uni` | The voice: built in, or the Python one (`assets/pilot_voice.py`); or `rec` (sox) and whisper.cpp to hear and `say` to speak |
| `pilot/engine.uni`, `pilot/native.uni`, `native/pilot_voice.c` | The built-in voice: turns, talking over Pilot, your voice; sherpa-onnx and the microphone and speakers |
| `pilot/kit.uni` | The built-in voice's library and models, downloaded on first use |
| `assets/pilot_mlx_server.py` | Pilot's own MLX model server |
| `pilot/speedtest.uni` | `--bench` |
| `pilot/apps.uni` | The apps on this Mac: matching a misheard name ("eye message" is Messages) |
| `pilot/servers.uni` | The built-in server, LM Studio, oMLX and Splash: their models, loading and unloading, MTP |
| `pilot/log.uni` | The debug log, `~/.pilot/pilot.log` |
| `pilot/overlay.uni` | The clear, click-through window Pilot draws rings, arrows and notes on (`pilot --overlay`) |
| `pilot/menubar.uni` | The menu bar item, the hotkey and the window; the agent on a worker thread |
| `pilot/history.uni` | Chats, like channels: what you said and what Pilot did, in `~/.pilot/conversations`, and their summaries |
| `pilot/memory.uni` | What Pilot remembers about you in every chat, in `~/.pilot/memory.md` |
| `pilot/macros.uni` | Saved commands, in `~/Library/Application Support/Pilot/macros.json` |
| `pilot/setup.uni` | Settings, and `--check` |
| `pilot/demo.uni`, `pilot/talk.uni` | The made-up Mac and model for the tour; the person at the terminal |

## Chat, conversations and memory (Dec 18, night)

Pilot has a chat window, laid out like ChatGPT's Mac app: open it with the speech-bubble
button in Pilot's window, or Open Chat in the menu. Typed and spoken commands go to the
same conversations.

- **Chats at the side**, like Claude Duet's channels, under Today, Yesterday, Previous 7
  days and so on. The pen starts a new chat (⌘N), named by its first message. Right-click a
  chat to clear or delete it; the panel button hides the list.
- **The chat itself:** your words on the right in a bubble with their time, Pilot's reply on
  the left in Markdown, and the steps it took folded into "Did 3 steps" above it. While Pilot
  works you see your message at once, each step as it runs and the reply as it is written.
  Type at the bottom and press Return; Talk starts a call in the same chat.
- **Memory:** the page at the foot of the list shows what Pilot remembers about you in every
  chat, each with a button to forget it. Say or type "remember that my standup is at 9:30",
  "forget that…" or "what do you remember about me?"; the model also keeps what you tell it
  about yourself (`remember "..."`). They live in `~/.pilot/memory.md`, which you can edit.
- **The model sees the whole chat:** every command, what Pilot did and said. Once a chat's
  commands pass about 6,000 characters, Pilot has the model summarize all but the newest 10,
  and the summary takes their place. Summaries are written only while nobody is speaking and
  no command runs, and one stops the moment you start to speak, so it never holds up a
  command.
- **Speed:** the chat goes at the start of the message, before the screen, and only grows
  from one command to the next, so the model's server keeps it in its cache; your memory is in
  the system message, which changes only when a fact does. While you speak, and from the first
  letter you type in the chat window, Pilot has the server read the chat and the screen, so
  the command itself adds only its own words. Hello, thanks, the memory and chat commands are
  answered at once without the model.
- Everything is kept in `~/.pilot/conversations` and `~/.pilot/memory.md`. `history = false`
  in `settings.toml` turns it all off.

### How the chat window moves

The look and motion borrow from two design videos ("10 high craft transitions" and "10
design tips") and from Pilot's own orb. Pictures and short GIFs of each are made by
`PILOT_SHOTS=dir uni test pilot/menubar.uni`.

- **Pilot's orb is its face:** beside each reply, in the header and on the empty chat. It
  breathes while listening on a call and turns while thinking or working, in the colour of
  what Pilot is doing. Under the chat's name, a line says what it is doing ("Working · step
  2", "On a call · listening", "Needs your answer").
- **Your message is in at once** in a warm gradient bubble (the speed rule from the videos:
  show it before the work is done).
- **Skeleton, then words:** Pilot's place in the reply is three shimmering bars until its
  words come, and they crossfade in.
- **Button to progress:** the send arrow turns into the turning orb while Pilot works, the two
  crossfading with a slight scale.
- **Steps:** each step's spinner turns into a check or a cross with a small pop; "Did 3
  steps" opens with a turning chevron.
- **Pill glide:** the highlight under the chat in use glides to the one you pick.
- **Search grows out of its icon** (⌘F) and folds back when you leave it empty.
- **Stage the focus:** when Pilot asks before it acts, the rest of the chat steps back and
  the question card stands out with an accent edge.
- **Animate less the more it is used:** most moves are quick springs under 250 ms. Only the
  orb and the shimmer run on a clock, and only while Pilot works or is on a call with the
  window in front, so an idle window costs nothing. With Reduce Motion on (System Settings >
  Accessibility > Display), they don't run at all.

## What changed after the test on your Mac (Dec 18, late night)

Run on the Mac itself, with typed commands sent to the menu bar Pilot, these were wrong or slow,
and each is fixed (times are from the command sent to Pilot saying it was done):

- **A cut-in that never let go.** Speech over a quick command ("open Brave") stopped it, ran as
  the next command, and stopped that one too, thousands of times a second until Pilot died.
  What was said over a command now runs once.
- **Words lost while you were still speaking.** Reading the screen ahead of the command waited
  for the page to load, and while waiting took your words as speech over Pilot: the turn
  wasn't heard for two minutes. That look no longer waits or listens.
- **Type a Command… didn't bring Pilot forward**, so what you typed went to the app in front.
- **Clicks on an app behind Pilot's window** (after a typed command) didn't reach it: the app
  read is now brought forward whenever it isn't the one in front.
- **Opening Brave or Slack took 2.2 s** where Finder took 0.25 s: Pilot waited out two seconds
  asking macOS which app was in front, which Chromium and Electron apps leave unanswered. It
  asks the app itself now: all opens take 0.23 to 0.26 s.
- **Switching windows went back and forth**, since the windows were numbered front first and
  the one just left became w2. The numbers now stay put while Pilot works, and the one you see
  is marked (this one).
- **Every command on a live page waited up to 10 s** (WhatsApp, a console with live figures
  says it is loading all the time). The first look of a command doesn't wait any more, a page
  that is busy but unchanged for 1.5 s counts as loaded, and going to another window or
  scrolling doesn't wait for loading at all. "go to the WhatsApp window": 7.6 s before, 0.8 s
  now; "scroll down": 4.8 s before, 0.8 s now.
- **Thanks and "what can you do"** went to the model (2 s); they are answered at once now,
  when they are all that was said.
- **`--voice-check` on a folder** heard 1 recording in 60: it kept the microphone open and
  left out every voice but the one Pilot has learned (yours). It now hears only the
  recordings, in any voice, and leaves the voiceprint alone. On 60 recordings in six accents
  made with macOS's voices, 49 came back word for word; 6 of the 11 misses were "uni lang".
- The log has milliseconds, and typed commands' timings, so a run can be timed from it.

## What changed after your fourth test (Dec 18, night)

**Hearing.** Five things made hearing worse, and each is fixed:

- Too many names. Pilot gave the speech model up to 100 names to expect (the apps on the Mac
  and the screen). Qwen3-ASR has room for 512 tokens in all, so the names crowded out the
  recording and the end of a command was cut off. It now gets at most 12 short names: six
  from the screen, then the apps. On 110 recorded commands in 15 accents, with noise, echo
  and pauses, 41% came back wrong as it was, and 14.5% with the short list in English.
- No language. Qwen guessed the language each time and wrote "hey" as 嘿. It's now told
  English (`language`), which on single words alone took mistakes from 22% to 7%.
- Too short a pause. 450 ms of silence ended a command, which cut "open... Brave" in two.
  It's now 700 ms (`end_ms`), and 1.6 s after a word that plainly goes on ("open", "to",
  "the", "and", "um").
- The start of "hey" was clipped. Pilot now keeps 512 ms from before you start speaking.
- On a very short sound, Qwen sometimes answered with its list of names ("Slack iMessage
  Juan José Safari…") instead of what was said. When three or more of the names come back
  in the order they were given, Pilot uses the fast model's words instead.

Played through the whole built-in voice here (28 of those commands, on this computer's CPU,
which is much slower than the Mac), 18 came back word for word and 4 more only differ in
ways that don't change the command ("Hello" for "Hey", "message" for "messages"). The rest
were heavy accents over noise: "Unileans" for "uni lang", "Slow down" for "Scroll down".

`voice_engine = "auto"` (the new default) uses the Python voice when its Python is there, as
it was before, and the built-in one otherwise. `voice_engine = "native"` picks the built-in.

**Calls stay on.** A call ended by itself after a command that heard nothing or after three
voice errors. Now only a goodbye, ⌥Space or the Talk button ends it. An empty turn is passed
over, and a voice that fails is started again.

**Small talk gets an answer.** "Hey", "how are you", "thanks" are answered in words, with
nothing done on the screen, and the model is told the same for any question that isn't a
command. Before, "how are you doing" with Slack in front had it read Slack out.

**Pilot knows the Mac.** With each command the model now gets the apps open (front to back,
with their windows), the default browser and the files you changed lately in Downloads,
Desktop and Documents; at the start of a conversation it gets every app installed. "Open
Brave" opens Brave Browser, "open my browser" the one you use, "open downloads" that folder,
and a new action, `file "name"`, finds a file with Spotlight and opens it. A short name
matches the app it starts ("Android" is Android Studio), and greetings and "open X" need no
model at all.

**Pilot and the model's server stay in step.** When the server refuses Pilot's key (oMLX's key
changed while Pilot ran: the 401), isn't running, or hasn't the model, Pilot reads oMLX's key
again, starts the server (opens oMLX, starts LM Studio's server, or starts the built-in one with
the model you picked, a Qwen if none was), loads the model, and runs the command again once. If
that fails, it says why in a sentence. The same happens when Pilot starts, and the Model tab
says what it did.

**Pilot's voice sounds as before.** The built-in voice used the int8 copy of Kokoro, which
sounds unlike the voice it was made from: on five sentences its sound was nearly as far from
the full model as a different speaker is. It now uses the full model (350 MB rather than
130 MB, and two to three times quicker on a CPU). The menu and the Model tab have a voice
picker with 14 English voices; picking one says a line in it.

**`--voice-check` takes a folder** of recordings, each with its words beside it
(`command.wav` and `command.txt`), and says how many it heard right.

## What changed in the third round (Dec 18, evening)

**The voice is built in.** Pilot no longer needs a Python for its voice. It runs on
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)'s C library (Apache-2.0), called from uni
(`native/pilot_voice.c`, `pilot/engine.uni`): Silero hears when you speak, Parakeet shows your
words as you say them, Qwen3-ASR hears the whole command, Kokoro answers, and CAM++ knows your
voice. The library and the models download the first time the voice starts, about 1.8 GB, into
`~/.pilot/voice`; the window shows a progress bar ("Getting Pilot's voice ready"). The old
Python voice is still there as `voice_engine = "python"`, and is used when the built-in one
can't start. On Linux here it heard "Open Slack and go to my messages." right, 3.5 s after a
2.5 s recording on a 4-core machine with no GPU.

**A built-in model server** (Built-in, the first choice in the Model tab). Pilot starts it
on port 8090 with the model you pick, from the MLX folders under `~/.lmstudio/models`,
`~/.omlx/models` and `~/.pilot/models`. It's made for one user asking Pilot's kind of
question:

- No queue and no batching: one request at a time, straight to the model.
- Pilot's system prompt is read once, when the model loads, and kept. Qwen4's linear-attention
  layers can't be cut back to a shared start, so the server keeps a checkpoint exactly where
  the system prompt ends, and one every 1,024 tokens after it. A new screen reads only the
  screen; a second command on the same screen reads little more than the command.
- Greedy decoding, thinking off, the weights kept in memory, large prefill steps.
- The MTP switch drafts with the model's own MTP head, when the checkpoint has one. If it
  hasn't, the switch says so.

It's `assets/pilot_mlx_server.py`, on mlx-vlm (which has Qwen4; mlx-lm doesn't yet) and mlx-lm
(both MIT). The ideas come from oMLX and Splash (both Apache-2.0): checkpoints for recurrent
state, warming the prompt, and token counts streamed at the end. No code was copied. On a
small random Qwen4 model here, its answers with the cache are the same as without.

**`--bench` times every server** with the same Pilot prompts, one server at a time, unloading
the model after each so only one copy is in memory: the built-in one (with MTP too), oMLX,
LM Studio, and Splash if it's installed. For each it gives the first word on a fresh prompt,
on a new screen and on a follow-up, and prefill and decode speed, then a table.

## What changed after your second test (Dec 18, afternoon)

What to try first, in this order:

1. **Slack, a link in a DM**: "open my DMs with Juan José", then "open the GitHub link he sent".
   Pilot now reads the whole chat, with each link's address (`link "…" -> https://…`), and
   opens it in the browser you have open (front to back: Brave, Chrome, Safari, Arc and
   others), else your default.
2. **Windows of one app**: with three Brave windows open, "go to the other Brave window", "the
   one with uni-lang", or "open a new window". The outline now lists them (`w1 "…" (this one),
   w2 "…"`), and `window w2` brings one forward.
3. **A slow page**: "go to github.com/michaelessiet/uni-lang and open the pull requests".
   After anything that goes somewhere (Return, a link, a URL, a new window), Pilot waits for the
   window to change and for the page to finish loading (macOS's AXLoaded and aria-busy, up to
   10 s) before it reads it again, and a target that isn't there yet is looked for again for
   two seconds before it counts as failed.
4. **Talking over Pilot**: on a call, say "no wait, open Mail instead" while it works or while
   it answers. It stops, and does what you said next; the model is told it was cut off, so
   "expand on that" or "open that" refer to what it was saying.
5. **A video playing**: play a YouTube video with people talking while on a call. Pilot learns
   your voice from your first three commands (said with nothing else playing), then ignores
   turns in other voices ("ignored … not your voice" in the window). It also knows which app is
   making sound, and asks the model to `ignore` words that weren't said to it.

Behind those:

- **Why it missed the Slack messages**: the outline stopped at 300 elements, in the order of
  the window, so Slack's sidebar used them all. Now elements outside the window and text that
  only repeats its row's name are left out, and when there's still too much, the sidebar keeps
  its first rows and the rest goes to the chat.
- **Faster looks**: reading the screen no longer asks every element for its actions (half the
  Accessibility calls), and the outline sent to the model is shorter.
- **Knowing your voice** runs CAM++ (a 30 MB speaker model from sherpa-onnx's GitHub releases,
  downloaded once to `~/.pilot/models`), about 50 ms a turn. On real recordings it scored the
  same speaker 0.55 to 0.89 and different speakers 0.12 to 0.21; a turn passes at 0.35, or
  0.45 while another app plays sound. Your voice is kept in `~/.pilot/voiceprint.npy`; if it
  learned the wrong voice, use menu bar icon > Forget My Voice. Without sherpa-onnx installed,
  this is off and everything else works.
- **Talking over Pilot while speakers play other sound** takes twice as long a burst of speech,
  so the video's voices don't stop it.

Not done: real echo cancellation of the Mac's own sound (it needs Apple's voice processing
or a system audio tap, which can't be tried here). The voice check and the `ignore` step do the
job meanwhile.

## What changed after your first run (Dec 18)

- **The crash** ("a shared mut value was changed while a call was using it") was in uni's own
  window code: macOS tells a window it lost focus while Pilot is still handling an event, and
  that wrote to state that was in use. uni now only marks it and reads the window's state on
  its next pass (`compiler/std/ui/host.macos.uni`, with a macOS test,
  `compiler/tests/objc/focus_in_handler.uni`).
- **Slack**: Pilot reads much deeper into the window and asks Electron apps for their full
  tree, waiting a moment for it the first time. The names in your command are matched to what's
  on the screen, accents and all ("Juan Jose" and "juanjo" find the row "Juan José"), and the
  model is told to click what is already there instead of searching. Follow-ups such as
  "choose the first one" keep the results just shown.
- **A failed step** is said out loud with the reason, and the call goes on.
- **Saved commands** are kept only when the screen proved the command worked. Text Pilot typed
  itself no longer counts as proof (that's how "Yamil" got saved).
- **Hearing**: Parakeet shows your words as you speak, and Qwen3-ASR (1.7B, 8-bit) hears the
  whole command, told your app names and the names on the screen. "open eye message" opens
  Messages, because app names are matched to the apps installed.
- **The text box**: Return sends, and there's a Send button.
- **A debug log** at `~/.pilot/pilot.log`: what was heard, the model's whole answer, each
  step, what failed and why, and the timing.
- **Before you start**, remove the bad "Yamil" saved command: menu bar icon > Forget Saved
  Commands, or the bin beside it in Saved.

## Morning test on your Mac

Everything compiles and its tests pass on Linux. The built-in voice and the built-in model
server ran here on Linux (the voice on its real models, the server on a small test model);
neither has run on a Mac yet, and its microphone and speaker code has only been compiled by
CI. The timings below are what to measure, not what was measured.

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

Build uni from this branch (it carries the streaming, Accessibility, input, global keys and
screen branches too):

```sh
cd ~/uni-lang && git fetch origin && git checkout claude/pilot-agent && git pull
(cd compiler && cargo build --release)
export PATH="$PWD/compiler/target/release:$PATH"
```

The voice needs nothing installed: the first time it starts, it downloads sherpa-onnx's
library and its five models from sherpa-onnx's GitHub releases, about 1.8 GB, into
`~/.pilot/voice` (`voice_dir` changes where). To try it on a recording without a call:

```sh
say -o /tmp/command.wav --data-format=LEI16@16000 "Open Slack and go to my messages"
uni run examples/31_pilot --voice-check /tmp/command.wav
```

It prints the download, then the words as heard, how long hearing took, and how soon Pilot
started saying them back. Your microphone is open during it too, so keep quiet.

The Python voice (`voice_engine = "python"`, mlx-audio in `~/.pilot/venv`) and `rec` with
whisper.cpp are still there as fallbacks, but aren't needed.

### 2. The model server

Pick the server and the model in Pilot's Model tab (or the menu bar icon's Model menu). Pilot
lists the models and loads the one you pick; an Unload button frees its memory.

- **Built-in** (`:8090`): Pilot's own MLX server, started by Pilot. It needs a Python with
  mlx-lm and mlx-vlm. Pilot uses `~/.pilot/mlx-venv` when there is one, else the Python inside
  oMLX.app. The venv is the safer choice, because oMLX's copy of mlx-vlm is its own fork:

  ```sh
  python3 -m venv ~/.pilot/mlx-venv
  ~/.pilot/mlx-venv/bin/pip install -U mlx-lm mlx-vlm
  ```

  What it says while loading is in `~/.pilot/mlx-server.log`.
- **oMLX** (`:8000`): its API loads and unloads models, keeps prompt caches between calls, and
  switches MTP per model.
- **LM Studio** (`:1234`) works as before. MTP is a draft model you pick in LM Studio's own
  model settings, so Pilot shows its switch greyed out with the reason.
- **Splash**: Pilot starts it (`splash serve`, port 8001) with the model you pick. It always
  uses its own draft model, so there's no MTP switch.
- **Thinking** is off: on your first run it cost 6 to 13 seconds a command. LM Studio ignores
  the request to turn it off that comes with each command, so switch it off in LM Studio's
  model settings too.

To see which is fastest on your Mac, quit nothing and run:

```sh
uni run examples/31_pilot --bench
```

It goes through Built-in (MTP off, then on), oMLX, LM Studio and Splash, each with the
Qwen4-35B-A3B model it finds (`--bench-model` names another), loading it, timing it and
unloading it before the next. oMLX and LM Studio have to be open to be included. The table
at the end has the first word on a fresh prompt, a new screen and a follow-up, then prefill
and decode speed. `--bench pilot,omlx` runs only those.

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

With the live voice, just speak: your words show as you say them, and a short pause ends the
command (`end_ms`, 700 ms; longer after a word that goes on). Without it, Pilot records with `rec` until a second of silence and
reads the recording with whisper.cpp, now with five beams and your app names as its prompt.

If it mishears you, try `--voice-check` with a recording of yourself
(`rec -r 16000 -c 1 /tmp/command.wav`, then Ctrl-C) and send me what it heard. Give it a folder
of recordings, each with a `.txt` of what you said beside it, and it counts how many it got
right.

### 6. Menu bar

```sh
uni run examples/31_pilot --menu-bar
```

A robot icon in the menu bar. Press ⌥Space in any app (the `hotkey` setting changes it), or
the Talk button, and a call starts, which turns the microphone on: Pilot keeps listening, acts or answers when you finish a
sentence, and listens again. Say "that's all", "bye" or "hang up", or press ⌥Space again to
end it, which turns the microphone off; nothing else ends it. Talking over Pilot stops it; with speakers rather than
headphones, Pilot only stops when you're clearly louder than its own voice.

The look is the overlay by default: a small bar at the bottom of the screen. Switch to the
window in the menu (Look) or the Model tab.

The timing line under each spoken command is the one to note: how long from when you stopped
talking to Pilot's first sound, and how long the model took. The same lines are in
`~/.pilot/pilot.log`. Things to look at:

- **At once**: what you typed or said shows straight away, with grey lines while the model
  thinks, which the steps replace as they run.
- **The Talk button** turns into a progress bar while Pilot works, and back when it's done.
- **Each step** appears as it runs, in plain words ("Click “Send”", "Press ⌘L"), with a
  spinner that becomes a green check.
- **A question** opens under its step and fades the others back; Return is yes, Escape no,
  or say it when the command was spoken. Otherwise Return sends what you typed.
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

## If something goes wrong

`~/.pilot/pilot.log` has each command as heard, the model's whole answer, each step, what
failed and why, and the timing. It keeps about 2 MB. Send me the lines around the problem.

## Not yet

- Pilot can't restart itself after a crash; start it again from the terminal.
- uni's window code still changes its state from a few other macOS callbacks (closing,
  resizing, the system's appearance). They weren't the cause of this crash, but they could
  cause the same kind.

- A screenshot fallback for apps that draw their content (games, some canvases): this branch now
  carries the screen pull request, but Pilot uses it only to list windows, not yet to show the
  model a picture.
- The drawing covers the main screen only.
- Closing the window with ⌘W leaves Pilot in the menu bar, but the hotkey doesn't open the
  window again yet; quit and start it again.
