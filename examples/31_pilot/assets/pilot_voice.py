"""Pilot's voice: one process that stays running, with its models loaded, and hears and speaks.

Pilot starts it with the Python that has mlx-audio (by default ~/.pilot/venv/bin/python) and
talks to it in lines of JSON: commands on its standard input, events on its standard output.
Everything runs on this Mac; nothing is sent anywhere.

Hearing: the microphone is open only during a call: the first "listen" opens it, and
{"op": "mic", "on": false} closes it when the call ends. Silero, a small voice-activity model, marks
each 32 ms of sound as speech or not. While Pilot listens, the words are shown as they are
said (Parakeet, a fast speech-to-text model, on what was said so far), and the end of a turn
is a short silence. The turn itself is transcribed by a more careful model (Qwen3-ASR by
default), which is told the words Pilot expects (the apps on this Mac and the names on the
screen) so that "iMessage" and "Juan José" come out as written. The last words are
transcribed as soon as the silence starts, so the text is usually ready the moment the turn
ends.

Speaking: Kokoro, a small natural voice, makes each sentence as it arrives and plays it into
one output stream that stays open, so the first sentence is heard while the rest is still
being written, and stopping is instant.

Interrupting: while Pilot speaks, speech that is louder than Pilot's own voice coming back
through the microphone stops it, and what is said becomes the next turn. While Pilot works on a
command, a "listen" with "wait_ms": 0 hears what is said over it.

Whose voice: Pilot learns the user's voice from the turns Pilot acted on ({"op": "mine"} after
each), as a speaker embedding (CAM++, a small model run with sherpa-onnx, downloaded once from
GitHub). Once it knows it, a turn in another voice (a video, someone else in the room) is not
passed on: it is told as "ignored", and Pilot goes on listening. Without sherpa-onnx this is off.
Each turn also says which other apps are playing sound (macOS 14.2 and later), so that Pilot can
be stricter when a video plays.

Commands, one JSON object a line:
  {"op": "listen", "wait_ms": 8000}          hear one turn; "wait_ms" is how long to wait for
                                             speech to start (counted after Pilot stops speaking)
  {"op": "cancel"}                           stop listening
  {"op": "mic", "on": false}                 close the microphone (a call ended); "listen"
                                             opens it again
  {"op": "say", "id": 3, "text": "..."}      speak text, after what is already queued
  {"op": "hush"}                             stop speaking now and forget what is queued
  {"op": "set", "barge": true, ...}          change a setting (see Settings)
  {"op": "words", "words": ["Slack", ...]}   the names to expect: app names, names on screen
  {"op": "mine"}                             the last turn was the user's: learn their voice
  {"op": "forget_voice"}                     forget the user's voice
  {"op": "quit"}

Events:
  {"ev": "ready", "stt": ..., "final_stt": ..., "tts": ..., "load_ms": ...}
  {"ev": "start"}                            speech started
  {"ev": "partial", "text": ...}             the words so far
  {"ev": "final", "text": ..., "after_ms": n, "stt_ms": n, "model": ..., "playing": [...],
   "voice": 0.62}                            the turn; it ended "after_ms" after the last word;
                                             "playing" are the other apps making sound, and
                                             "voice" how like the user's voice it was (-1 for
                                             not known yet)
  {"ev": "ignored", "text": ..., "voice": 0.1, "why": ...}
                                             a turn not in the user's voice, not passed on
  {"ev": "voice", "known": true, "turns": 3}  how well Pilot knows the user's voice
  {"ev": "nothing"}                          no speech before "wait_ms" ran out
  {"ev": "sound", "id": 3}                   the first sound of "say" 3 is playing
  {"ev": "said", "id": 3}                    "say" 3 has been played to the end
  {"ev": "barge"}                            the user spoke over Pilot, which stopped
  {"ev": "warn", "message": ...}             something didn't work but Pilot carries on
  {"ev": "error", "message": ...}

Comparing models on one recording, to pick the one that hears you best:
  python pilot_voice.py --compare command.wav [--models a,b,c] [--words "Slack, Juan José"]
"""

import inspect
import json
import queue
import re
import sys
import threading
import time
from collections import deque

import numpy as np

MIC_RATE = 16000
FRAME = 512  # Silero's window at 16 kHz: 32 ms
FRAME_MS = 1000.0 * FRAME / MIC_RATE


class Settings:
    # The words so far, while the user speaks: fast.
    stt = "mlx-community/parakeet-tdt-0.6b-v2"
    # The turn, once it ends: careful, and told the names to expect. Empty to use `stt`.
    final_stt = "mlx-community/Qwen3-ASR-1.7B-8bit"
    language = "en"
    # A file of names to expect, one a line (more come with the "words" op).
    words_file = ""
    tts = "mlx-community/Kokoro-82M-bf16"
    vad = "mlx-community/silero-vad"
    voice = "af_heart"
    speed = 1.0
    # A turn ends after this much silence.
    end_ms = 700
    # ...or this much more when the words so far can't end a command ("open", "send it to").
    unfinished_ms = 900
    # Speech starts after this many frames over the threshold.
    start_frames = 3
    threshold = 0.5
    # How often the words so far are transcribed, while the user speaks.
    partial_ms = 350
    # The longest turn.
    longest_ms = 30000
    # Whether speaking over Pilot stops it, and how sure that has to be.
    barge = True
    barge_threshold = 0.8
    barge_frames = 8
    # How much louder than Pilot's own voice in the microphone the user must be.
    barge_over_echo = 2.5
    # A short soft tick when a turn ends, so the user knows they were heard.
    chime = True
    # Whether the microphone stays open between calls (it opens with the first listen).
    mic_always = False
    # Knowing the user's voice: "auto" when sherpa-onnx is installed, or "off".
    speaker = "auto"
    speaker_model = "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx"
    # Where the user's voice is kept, and the model; empty for ~/.pilot.
    speaker_dir = ""
    # How like the user's voice a turn must be (cosine similarity, -1 to 1), and how much more
    # while another app plays sound.
    speaker_threshold = 0.35
    speaker_stricter = 0.1
    # Turns of the user's voice to learn before it is used.
    speaker_learn = 3


SETTABLE = {
    "voice": str, "speed": float, "end_ms": int, "threshold": float, "partial_ms": int,
    "barge": bool, "barge_threshold": float, "barge_frames": int, "barge_over_echo": float,
    "chime": bool, "language": str, "speaker_threshold": float, "speaker_stricter": float,
}

# The most names given to a model at once: more slows it and blurs the hint.
MOST_WORDS = 12
# And no more than this many characters: Qwen3-ASR reads the names before the audio, and a
# long list leaves less room for what was said.
MOST_WORD_CHARS = 160

UNFINISHED = set("open launch start close quit switch go send reply tell message text email call search find show play read type write say ask click press select move put add remind set turn to the a an my your his her their our this that for with on in into at of from about and or but then so if is are uh um erm like".split())


def unfinished(words):
    """Whether the words so far plainly go on: they end in a word that can't end a command."""
    t = (words or "").strip()
    if not t:
        return False
    if t.endswith(",") or t.endswith("-"):
        return True
    ws = ["".join(c for c in w.lower() if "a" <= c <= "z") for w in t.split()]
    ws = [w for w in ws if w]
    return bool(ws) and ws[-1] in UNFINISHED

# Models to compare when --models isn't given.
COMPARE = [
    "mlx-community/parakeet-tdt-0.6b-v2",
    "mlx-community/whisper-large-v3-turbo-asr-fp16",
    "mlx-community/Qwen3-ASR-0.6B-8bit",
    "mlx-community/Qwen3-ASR-1.7B-8bit",
]

_out_lock = threading.Lock()


def emit(**event):
    line = json.dumps(event, ensure_ascii=False)
    with _out_lock:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()


# ---- Text

_SENTENCE_END = re.compile(r"(?<=[.!?…])[\"')\]]*\s+")


def sentences(text):
    """Text cut into sentences, each with its closing punctuation; short pieces are joined to
    the next so that Kokoro is not given a word at a time."""
    parts = [p.strip() for p in _SENTENCE_END.split(text.strip()) if p.strip()]
    out = []
    for p in parts:
        if out and len(out[-1]) < 12:
            out[-1] = out[-1] + " " + p
        else:
            out.append(p)
    return out


def clean_words(words):
    """The names to expect, trimmed, without repeats, and no more than MOST_WORDS."""
    out, seen, chars = [], set(), 0
    for w in words or []:
        w = " ".join(str(w).replace(",", " ").split())
        if not w or len(w) > 40 or w.lower() in seen or chars + len(w) + 1 > MOST_WORD_CHARS:
            continue
        chars += len(w) + 1
        seen.add(w.lower())
        out.append(w)
        if len(out) >= MOST_WORDS:
            break
    return out


def bias_args(generate, words, language):
    """The arguments that tell a model's `generate` the names to expect and the language, for
    the models that take them by name (Qwen3-ASR and Whisper take hotwords; Parakeet takes
    neither and gets none)."""
    try:
        params = inspect.signature(generate).parameters
    except (TypeError, ValueError):
        return {}
    args = {}
    if words:
        if "hotwords" in params:
            args["hotwords"] = list(words)
        elif "initial_prompt" in params:
            args["initial_prompt"] = ", ".join(words) + "."
    if language and "language" in params:
        args["language"] = language
    return args


def echoes_names(text, words):
    """Whether `text` only reads back the names it was told to expect: on very short sounds
    Qwen3-ASR can answer with its hotword list in place of what was said. Three or more of the
    names, in the order they were given, is that."""
    t, at, found = (text or "").lower(), 0, 0
    for w in words or []:
        name = str(w).lower()
        if not name:
            continue
        i = t.find(name, at)
        if i >= 0:
            found += 1
            at = i + len(name)
    return found >= 3


def clean_transcript(text):
    """A transcript on one line, without marks for what was not speech."""
    text = re.sub(r"\[[^\]]*\]|\([^)]*\)", " ", text or "")
    return " ".join(text.split())


# ---- Hearing: the state of one turn, with no audio device or model, so it can be tested.


class Turn:
    """Decides, frame by frame, when speech starts and when the turn ends, and keeps the
    audio of the turn with a little from before it started."""

    PREROLL = 16  # frames kept from before speech started: 512 ms, so "hey" keeps its h

    def __init__(self, settings, wait_ms):
        self.s = settings
        self.wait_ms = wait_ms
        self.waited_ms = 0.0
        self.started = False
        self.over = 0  # frames over the threshold in a row, before the start
        self.silence_ms = 0.0
        self.length_ms = 0.0
        self.preroll = deque(maxlen=self.PREROLL)
        self.frames = []
        self.voiced = 0  # frames of speech so far
        self.since_partial_ms = 0.0
        self.need_ms = 0  # the silence that ends this turn, when longer than end_ms

    def push(self, frame, probability):
        """One frame and its probability of speech; returns what happened: "start", "end",
        "nothing" (no speech in time), or None."""
        speech = probability >= self.s.threshold
        if not self.started:
            self.preroll.append(frame)
            self.waited_ms += FRAME_MS
            self.over = self.over + 1 if speech else 0
            if self.over >= self.s.start_frames:
                self.started = True
                self.frames = list(self.preroll)
                self.voiced = self.over
                return "start"
            if self.wait_ms > 0 and self.waited_ms >= self.wait_ms:
                return "nothing"
            return None
        self.frames.append(frame)
        self.length_ms += FRAME_MS
        self.since_partial_ms += FRAME_MS
        if speech:
            self.silence_ms = 0.0
            self.voiced += 1
        else:
            self.silence_ms += FRAME_MS
        end = max(self.s.end_ms, self.need_ms)
        if self.silence_ms >= end or self.length_ms >= self.s.longest_ms:
            return "end"
        return None

    def audio(self):
        if not self.frames:
            return np.zeros(0, dtype=np.float32)
        return np.concatenate(self.frames).astype(np.float32)

    def wants_partial(self):
        if self.started and self.silence_ms == 0 and self.since_partial_ms >= self.s.partial_ms:
            self.since_partial_ms = 0.0
            return True
        return False

    def wants_early_final(self):
        """True once, when the silence that may end the turn has lasted a moment: the words are
        transcribed then, before the turn is known to have ended."""
        return self.started and abs(self.silence_ms - 160.0) < FRAME_MS / 2


class Barge:
    """Decides when the user speaks over Pilot: speech that is likely, lasts a moment, and is
    louder than Pilot's own voice heard back through the microphone."""

    def __init__(self, settings):
        self.s = settings
        self.echo = 0.0  # the level of Pilot's voice in the microphone, learned as it speaks
        self.run = 0

    def push(self, level, probability, speaking_ms, others=False):
        # The first half second of each reply teaches the echo's level, and cannot interrupt.
        if speaking_ms < 500:
            self.echo = max(self.echo * 0.9, level)
            self.run = 0
            return False
        loud = level > self.echo * self.s.barge_over_echo + 0.004
        if not loud:
            # Pilot's voice gets louder and quieter as it speaks: follow it, slowly.
            self.echo = max(self.echo * 0.995, 0.8 * self.echo + 0.2 * level)
        if probability >= self.s.barge_threshold and loud:
            self.run += 1
        else:
            self.run = 0
        # Another app's sound is not Pilot's echo and may be loud: be twice as sure then.
        return self.run >= self.s.barge_frames * (2 if others else 1)

    def reset(self):
        self.echo = 0.0
        self.run = 0


def rms(frame):
    return float(np.sqrt(np.mean(np.square(frame)))) if len(frame) else 0.0


# ---- Whose voice: the user's, learned from their turns.


def unit(v):
    v = np.asarray(v, dtype=np.float32).reshape(-1)
    n = float(np.linalg.norm(v))
    return v / n if n > 0 else v


class Voiceprint:
    """The user's voice as the mean of embeddings of turns they said, and how alike a new turn
    is. Has no model in it, so it can be tested; `Speaker` makes the embeddings."""

    def __init__(self, learn=3):
        self.learn = learn
        self.sum = None
        self.turns = 0

    def known(self):
        return self.turns >= self.learn and self.sum is not None

    def add(self, embedding):
        e = unit(embedding)
        if self.sum is None:
            self.sum = e.copy()
        elif self.turns >= 50:
            # Keep up with the voice slowly, as a voice and its microphone change.
            self.sum = self.sum * 0.98 + e
        else:
            self.sum = self.sum + e
        self.turns += 1

    def score(self, embedding):
        if self.sum is None:
            return -1.0
        return float(unit(self.sum) @ unit(embedding))

    def to_array(self):
        return np.concatenate([[float(self.turns)], self.sum]).astype(np.float32)

    @staticmethod
    def from_array(a, learn=3):
        vp = Voiceprint(learn)
        a = np.asarray(a, dtype=np.float32).reshape(-1)
        if len(a) > 1:
            vp.turns = int(a[0])
            vp.sum = a[1:].copy()
        return vp


def judge(score, known, threshold, voiced_ms, playing, stricter=0.1):
    """Whether a turn is passed on, and why not: a known voice must be like enough, more so
    while another app plays sound; a turn too short to judge well is let through unless it is
    plainly someone else's."""
    if not known or score < -0.99:
        return True, ""
    # With nothing else playing, only a voice plainly not the user's is left out.
    bar = threshold + stricter if playing else threshold - 0.15
    if voiced_ms < 800:
        bar -= 0.15
    if score >= bar:
        return True, ""
    return False, f"not your voice ({score:.2f}, needs {bar:.2f})"


class Speaker:
    """Makes speaker embeddings with sherpa-onnx, loading in the background (the model is
    downloaded the first time), and keeps the user's voiceprint in a file."""

    def __init__(self, settings):
        import os

        self.s = settings
        base = settings.speaker_dir or os.path.join(os.path.expanduser("~"), ".pilot")
        self.model_path = os.path.join(base, "models", os.path.basename(settings.speaker_model))
        self.print_path = os.path.join(base, "voiceprint.npy")
        self.extractor = None
        self.failed = ""
        self.print = Voiceprint(settings.speaker_learn)
        try:
            self.print = Voiceprint.from_array(np.load(self.print_path), settings.speaker_learn)
        except Exception:
            pass
        threading.Thread(target=self._load, daemon=True).start()

    def _load(self):
        import os
        import urllib.request

        try:
            import sherpa_onnx

            if not os.path.exists(self.model_path):
                os.makedirs(os.path.dirname(self.model_path), exist_ok=True)
                part = self.model_path + ".part"
                urllib.request.urlretrieve(self.s.speaker_model, part)
                os.replace(part, self.model_path)
            config = sherpa_onnx.SpeakerEmbeddingExtractorConfig(model=self.model_path, num_threads=1, debug=False, provider="cpu")
            self.extractor = sherpa_onnx.SpeakerEmbeddingExtractor(config)
            emit(ev="voice", known=self.print.known(), turns=self.print.turns)
        except Exception as e:
            self.failed = f"{type(e).__name__}: {e}"
            emit(ev="warn", message=f"knowing your voice is off: {self.failed}")

    def ready(self):
        return self.extractor is not None

    def embed(self, audio):
        if self.extractor is None or len(audio) < MIC_RATE // 2:
            return None
        stream = self.extractor.create_stream()
        stream.accept_waveform(sample_rate=MIC_RATE, waveform=np.asarray(audio, dtype=np.float32))
        stream.input_finished()
        if not self.extractor.is_ready(stream):
            return None
        return np.array(self.extractor.compute(stream), dtype=np.float32)

    def learn(self, embedding):
        import os

        was = self.print.known()
        self.print.add(embedding)
        try:
            os.makedirs(os.path.dirname(self.print_path), exist_ok=True)
            np.save(self.print_path, self.print.to_array())
        except OSError:
            pass
        if self.print.known() != was or self.print.turns <= self.s.speaker_learn:
            emit(ev="voice", known=self.print.known(), turns=self.print.turns)

    def forget(self):
        import os

        self.print = Voiceprint(self.s.speaker_learn)
        try:
            os.remove(self.print_path)
        except OSError:
            pass
        emit(ev="voice", known=False, turns=0)


# ---- Other apps' sound: which processes are playing audio now (Core Audio, macOS 14.2+).


def _fourcc(code):
    return int.from_bytes(code.encode("ascii"), "big")


class Playing:
    """Lists the other processes playing sound, by name, through Core Audio's process objects.
    Gives None where that can't be read (older macOS, not a Mac)."""

    def __init__(self):
        self.ok = False
        try:
            import ctypes
            import ctypes.util
            import os

            self.ct = ctypes
            self.ca = ctypes.CDLL("/System/Library/Frameworks/CoreAudio.framework/CoreAudio")
            self.proc = ctypes.CDLL(ctypes.util.find_library("proc") or "/usr/lib/libproc.dylib")

            class Address(ctypes.Structure):
                _fields_ = [("selector", ctypes.c_uint32), ("scope", ctypes.c_uint32), ("element", ctypes.c_uint32)]

            self.Address = Address
            self.me = os.getpid()
            self.ok = True
        except Exception:
            self.ok = False
        self.cache = (0.0, None)

    def _get(self, obj, selector, kind, count=None):
        ct = self.ct
        addr = self.Address(_fourcc(selector), _fourcc("glob"), 0)
        size = ct.c_uint32(0)
        if self.ca.AudioObjectGetPropertyDataSize(ct.c_uint32(obj), ct.byref(addr), 0, None, ct.byref(size)) != 0:
            return None
        n = count if count is not None else max(1, size.value // ct.sizeof(kind))
        buf = (kind * n)()
        size = ct.c_uint32(ct.sizeof(buf))
        if self.ca.AudioObjectGetPropertyData(ct.c_uint32(obj), ct.byref(addr), 0, None, ct.byref(size), buf) != 0:
            return None
        return list(buf)[: size.value // ct.sizeof(kind)]

    def name(self, pid):
        buf = self.ct.create_string_buffer(256)
        if self.proc.proc_name(int(pid), buf, 256) <= 0:
            return ""
        return app_name(buf.value.decode("utf-8", "replace"))

    def now(self):
        if not self.ok:
            return None
        at, last = self.cache
        if time.monotonic() - at < 1.0:
            return last
        try:
            ct = self.ct
            objects = self._get(1, "prs#", ct.c_uint32) or []
            names = []
            for o in objects:
                running = self._get(o, "piro", ct.c_uint32, 1)
                if not running or not running[0]:
                    continue
                pid = (self._get(o, "ppid", ct.c_int32, 1) or [0])[0]
                if pid == self.me or pid <= 0:
                    continue
                n = self.name(pid)
                if n and n not in names:
                    names.append(n)
            result = names
        except Exception:
            result = None
        self.cache = (time.monotonic(), result)
        return result


def app_name(process):
    """An app's name from its process's: "Brave Browser Helper (Renderer)" is "Brave Browser",
    "com.apple.WebKit.GPU" is "Safari"."""
    n = process.strip()
    if n.startswith("com.apple.WebKit"):
        return "Safari"
    n = re.sub(r"\s*\(.*\)$", "", n)
    n = re.sub(r"\s+Helper$", "", n)
    return n


# ---- Speaking: one output stream that stays open.


class Mouth:
    def __init__(self, rate):
        self.rate = rate
        self.lock = threading.Lock()
        self.chunks = deque()  # (id, samples, first, last)
        self.events = deque()  # ("sound" | "said", id), from the audio thread
        self.playing_since = None
        self.stream = None

    def open(self, sd):
        self.stream = sd.OutputStream(
            samplerate=self.rate, channels=1, dtype="float32", blocksize=480, callback=self._fill
        )
        self.stream.start()

    def _fill(self, outdata, frames, _time, _status):
        outdata.fill(0)
        filled = 0
        with self.lock:
            while filled < frames and self.chunks:
                cid, samples, first, last = self.chunks[0]
                if first:
                    self.events.append(("sound", cid))
                    self.chunks[0] = (cid, samples, False, last)
                    if self.playing_since is None:
                        self.playing_since = time.monotonic()
                n = min(frames - filled, len(samples))
                outdata[filled:filled + n, 0] = samples[:n]
                filled += n
                if n == len(samples):
                    self.chunks.popleft()
                    if last:
                        self.events.append(("said", cid))
                else:
                    self.chunks[0] = (cid, samples[n:], False, last)
            if not self.chunks:
                self.playing_since = None

    def queue(self, cid, samples, first, last):
        with self.lock:
            self.chunks.append((cid, np.asarray(samples, dtype=np.float32).reshape(-1), first, last))

    def hush(self):
        with self.lock:
            dropped = {c[0] for c in self.chunks}
            self.chunks.clear()
            self.playing_since = None
        return dropped

    def speaking_ms(self):
        with self.lock:
            if self.playing_since is None:
                return None
            return (time.monotonic() - self.playing_since) * 1000.0

    def busy(self):
        with self.lock:
            return bool(self.chunks)

    def take_events(self):
        with self.lock:
            out = list(self.events)
            self.events.clear()
        return out


def tick(rate):
    """A soft, short tick: 50 ms of a falling tone."""
    t = np.arange(int(rate * 0.05)) / rate
    tone = np.sin(2 * np.pi * (880 - 2400 * t) * t) * np.exp(-t * 60)
    return (0.12 * tone).astype(np.float32)


# ---- The engine: one thread does all the work with models, since MLX is happiest that way.


class Engine:
    def __init__(self, settings, stt, tts, vad, sd, final_stt=None, words=()):
        import mlx.core as mx

        self.mx = mx
        self.s = settings
        self.stt = stt
        self.final_stt = final_stt or stt
        self.words = clean_words(words)
        self.tts = tts
        self.vad = vad
        self.vad_state = vad.initial_state(sample_rate=MIC_RATE)
        self.mic = queue.Queue()
        self.commands = queue.Queue()
        self.mouth = Mouth(getattr(tts, "sample_rate", 24000))
        self.mouth.open(sd)
        self.tick = tick(self.mouth.rate)
        self.speech = deque()  # (id, text) to make into sound
        self.generation = 0  # raised by hush, so sentences made before it are dropped
        self.turn = None
        self.listen_wait = None  # a listen asked for while Pilot spoke
        self.early = None  # (voiced frames, text) transcribed as the silence began
        self.last_voice = None
        self.barge = Barge(settings)
        self.sd = sd
        self.mic_stream = None
        self.playing = Playing()
        self.speaker = None
        if settings.speaker != "off":
            try:
                import sherpa_onnx  # noqa: F401

                self.speaker = Speaker(settings)
            except ImportError:
                emit(ev="warn", message="knowing your voice is off: sherpa-onnx isn't installed")
        # The last turn passed on, for "mine": its voice, and whether other sound was playing.
        self.last_embedding = None
        self.last_playing = False
        if settings.mic_always:
            self.open_mic()

    def open_mic(self):
        if self.mic_stream is not None:
            return
        self.vad_state = self.vad.initial_state(sample_rate=MIC_RATE)
        self.mic_stream = self.sd.InputStream(
            samplerate=MIC_RATE, channels=1, dtype="float32", blocksize=FRAME, callback=self._heard
        )
        self.mic_stream.start()

    def close_mic(self):
        """Closes the microphone, so macOS shows it off, and forgets what it heard."""
        stream, self.mic_stream = self.mic_stream, None
        if stream is not None:
            stream.stop()
            stream.close()
        self.turn = None
        self.listen_wait = None
        self.early = None
        self.barge.reset()
        while True:
            try:
                self.mic.get_nowait()
            except queue.Empty:
                break

    def _heard(self, indata, _frames, _time, _status):
        self.mic.put(indata[:, 0].copy())

    # -- models

    def probability(self, frame):
        p, self.vad_state = self.vad.feed(frame, self.vad_state, sample_rate=MIC_RATE)
        self.mx.eval(p)
        return float(np.array(p).reshape(-1)[0])

    def transcribe(self, audio, final=False):
        if len(audio) < MIC_RATE // 5:
            return ""
        model = self.final_stt if final else self.stt
        args = bias_args(model.generate, self.words, self.s.language) if final else {}
        try:
            result = model.generate(self.mx.array(audio), **args)
        except Exception as e:
            if not final or model is self.stt:
                raise
            # The careful model failed on this turn: the fast one's words are better than none.
            emit(ev="warn", message=f"{type(e).__name__}: {e}")
            result = self.stt.generate(self.mx.array(audio))
        text = clean_transcript(getattr(result, "text", "") or "")
        if final and model is not self.stt and echoes_names(text, self.words):
            # Only the names read back is not what was said: the fast model's words are.
            text = clean_transcript(getattr(self.stt.generate(self.mx.array(audio)), "text", "") or "")
        return text

    def make_sound(self, text):
        parts = []
        for r in self.tts.generate(text, voice=self.s.voice, speed=self.s.speed, lang_code=self.s.voice[:1] or "a"):
            parts.append(np.array(r.audio, dtype=np.float32).reshape(-1))
        return np.concatenate(parts) if parts else np.zeros(0, dtype=np.float32)

    # -- the loop

    def run(self):
        while True:
            # Commands first: a hush must not wait for anything.
            while True:
                try:
                    cmd = self.commands.get_nowait()
                except queue.Empty:
                    break
                if not self.command(cmd):
                    return
            # Every frame the microphone has given.
            heard = False
            while True:
                try:
                    frame = self.mic.get_nowait()
                except queue.Empty:
                    break
                heard = True
                self.frame(frame)
            for kind, cid in self.mouth.take_events():
                if cid >= 0:
                    emit(ev=kind, id=cid)
            # Then one sentence to speak, if any is waiting: one at a time, so that hearing
            # never waits long.
            if self.speech:
                self.speak_next()
                continue
            if not heard:
                try:
                    self.frame(self.mic.get(timeout=0.02))
                except queue.Empty:
                    pass

    def command(self, cmd):
        op = cmd.get("op")
        if op == "quit":
            return False
        if op == "say":
            cid = cmd.get("id", 0)
            parts = sentences(cmd.get("text", ""))
            for i, p in enumerate(parts):
                self.speech.append((self.generation, cid, p, i == 0, i == len(parts) - 1))
            if not parts:
                emit(ev="said", id=cid)
        elif op == "hush":
            self.hush()
        elif op == "listen":
            self.open_mic()
            self.start_listening(int(cmd.get("wait_ms", 8000)))
        elif op == "mic":
            if cmd.get("on", True):
                self.open_mic()
            elif not self.s.mic_always:
                self.close_mic()
        elif op == "cancel":
            self.turn = None
            self.listen_wait = None
        elif op == "words":
            self.words = clean_words(cmd.get("words", []))
        elif op == "mine":
            # The last turn was the user's, said with no other sound playing: learn from it.
            if self.speaker is not None and self.last_embedding is not None and not self.last_playing:
                self.speaker.learn(self.last_embedding)
            self.last_embedding = None
        elif op == "forget_voice":
            if self.speaker is not None:
                self.speaker.forget()
        elif op == "set":
            for k, v in cmd.items():
                if k in SETTABLE:
                    setattr(self.s, k, SETTABLE[k](v))
        return True

    def hush(self):
        self.generation += 1
        self.speech.clear()
        for cid in self.mouth.hush():
            if cid >= 0:
                emit(ev="said", id=cid)

    def start_listening(self, wait_ms):
        if self.turn is not None and self.turn.started:
            # The user is already speaking (over Pilot while it worked): that turn goes on.
            return
        if self.mouth.busy() or self.speech:
            # The wait starts once Pilot has finished speaking; speech before then interrupts.
            self.listen_wait = wait_ms
            return
        self.turn = Turn(self.s, wait_ms)
        self.early = None

    def speak_next(self):
        gen, cid, text, first, last = self.speech.popleft()
        try:
            sound = self.make_sound(text)
        except Exception as e:  # a sentence Kokoro can't say is skipped, not fatal
            emit(ev="error", message=f"Kokoro: {e}")
            sound = np.zeros(0, dtype=np.float32)
        if gen != self.generation:
            return
        if len(sound) == 0:
            sound = np.zeros(1, dtype=np.float32)
        self.mouth.queue(cid, sound, first, last)

    def frame(self, frame):
        p = self.probability(frame)
        speaking_ms = self.mouth.speaking_ms()
        if speaking_ms is not None:
            if self.s.barge and self.barge.push(rms(frame), p, speaking_ms, others=bool(self.playing.now())):
                self.hush()
                self.barge.reset()
                emit(ev="barge")
                self.turn = Turn(self.s, 0)
                self.turn.started = True
                self.turn.frames = [frame]
                self.listen_wait = None
                emit(ev="start")
            return
        self.barge.reset()
        if self.turn is None and self.listen_wait is not None and not self.speech:
            self.turn = Turn(self.s, self.listen_wait)
            self.listen_wait = None
            self.early = None
        if self.turn is None:
            return
        what = self.turn.push(frame, p)
        if p >= self.s.threshold:
            self.last_voice = time.monotonic()
        if what == "start":
            self.last_voice = time.monotonic()
            emit(ev="start")
        elif what == "nothing":
            self.turn = None
            emit(ev="nothing")
        elif what == "end":
            self.finish()
        elif self.turn.wants_early_final():
            self.early = (self.turn.voiced, self.transcribe(self.turn.audio(), final=True))
            self.wait_for(self.early[1])
        elif self.turn.wants_partial():
            text = self.transcribe(self.turn.audio())
            if text:
                self.wait_for(text)
                emit(ev="partial", text=text)

    def wait_for(self, words):
        self.turn.need_ms = self.s.end_ms + self.s.unfinished_ms if unfinished(words) else 0

    def finish(self):
        turn = self.turn
        self.turn = None
        if self.s.chime:
            self.mouth.queue(-1, self.tick, False, False)
        began = time.monotonic()
        if self.early is not None and self.early[0] == turn.voiced:
            text = self.early[1]
        else:
            text = self.transcribe(turn.audio(), final=True)
        self.early = None
        after = (time.monotonic() - self.last_voice) * 1000.0 if self.last_voice else 0.0
        model = self.s.final_stt or self.s.stt
        playing = self.playing.now() or []
        score, known, embedding = -1.0, False, None
        if self.speaker is not None and self.speaker.ready() and text:
            try:
                embedding = self.speaker.embed(turn.audio())
            except Exception as e:
                emit(ev="warn", message=f"voice check: {type(e).__name__}: {e}")
            if embedding is not None:
                known = self.speaker.print.known()
                score = self.speaker.print.score(embedding) if known else -1.0
        passed, why = judge(score, known, self.s.speaker_threshold, turn.voiced * FRAME_MS, bool(playing), self.s.speaker_stricter)
        if not passed:
            emit(ev="ignored", text=text, voice=round(score, 3), why=why, playing=playing)
            # Not the user: listen on, for as long as this turn was waited for.
            self.turn = Turn(self.s, turn.wait_ms)
            return
        self.last_embedding = embedding
        self.last_playing = bool(playing)
        emit(ev="final", text=text, after_ms=int(after), stt_ms=int((time.monotonic() - began) * 1000), model=model, playing=playing, voice=round(score, 3))


def read_commands(engine):
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            engine.commands.put(json.loads(line))
        except ValueError:
            emit(ev="error", message=f"not JSON: {line[:80]}")
    engine.commands.put({"op": "quit"})


def read_words(path):
    if not path:
        return []
    try:
        with open(path, encoding="utf-8") as f:
            return [line.strip() for line in f if line.strip()]
    except OSError as e:
        emit(ev="warn", message=f"can't read {path}: {e}")
        return []


def parse_args(argv):
    """Settings from `--key value` pairs, and the other options (compare, models, words)."""
    s = Settings()
    extra = {}
    for i in range(0, len(argv) - 1, 2):
        key = argv[i].lstrip("-").replace("-", "_")
        if hasattr(Settings, key) and not key.startswith("_"):
            kind = type(getattr(Settings, key))
            setattr(s, key, (argv[i + 1] in ("1", "true", "yes")) if kind is bool else kind(argv[i + 1]))
        else:
            extra[key] = argv[i + 1]
    return s, extra


def compare(path, models, words, language):
    """Transcribes one recording with each model and prints what each heard, and how fast."""
    from mlx_audio.stt.utils import load as load_stt

    print(f"Names given: {', '.join(words) if words else '(none)'}")
    for name in models:
        try:
            began = time.monotonic()
            model = load_stt(name)
            load_ms = (time.monotonic() - began) * 1000
            args = bias_args(model.generate, words, language)
            model.generate(path, **args)  # once to warm it
            began = time.monotonic()
            result = model.generate(path, **args)
            ms = (time.monotonic() - began) * 1000
            hint = "with names" if ("hotwords" in args or "initial_prompt" in args) else "no names"
            text = clean_transcript(getattr(result, "text", "") or "")
            print(f"{name}\n  {ms:6.0f} ms ({hint}, loaded in {load_ms / 1000:.1f} s): {text}")
        except Exception as e:
            print(f"{name}\n  failed: {type(e).__name__}: {e}")
        sys.stdout.flush()
    return 0


def main():
    s, extra = parse_args(sys.argv[1:])
    words = read_words(s.words_file)
    if "words" in extra:
        words += [w.strip() for w in extra["words"].split(",")]
    if "compare" in extra:
        models = [m.strip() for m in extra.get("models", ",".join(COMPARE)).split(",") if m.strip()]
        return compare(extra["compare"], models, clean_words(words), s.language)
    began = time.monotonic()
    try:
        import sounddevice as sd
        from mlx_audio.stt.utils import load as load_stt
        from mlx_audio.tts.utils import load as load_tts
        from mlx_audio.vad import load as load_vad

        stt = load_stt(s.stt)
        final_stt = None
        if s.final_stt and s.final_stt != s.stt:
            try:
                final_stt = load_stt(s.final_stt)
            except Exception as e:
                # Hearing still works with the fast model alone.
                emit(ev="warn", message=f"{s.final_stt} didn't load ({type(e).__name__}: {e}); using {s.stt}")
                s.final_stt = ""
        tts = load_tts(s.tts)
        vad = load_vad(s.vad)
        engine = Engine(s, stt, tts, vad, sd, final_stt=final_stt, words=words)
        # A first sentence warms Kokoro, so the first reply isn't slower than the rest.
        engine.make_sound("Ready.")
    except Exception as e:
        emit(ev="error", message=f"{type(e).__name__}: {e}")
        return 1
    emit(ev="ready", stt=s.stt, final_stt=s.final_stt or s.stt, tts=s.tts, voice=s.voice, load_ms=int((time.monotonic() - began) * 1000))
    threading.Thread(target=read_commands, args=(engine,), daemon=True).start()
    engine.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
