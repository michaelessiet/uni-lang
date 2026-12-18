"""Tests for Pilot's voice process (assets/pilot_voice.py) with made-up models and audio
devices, so they run anywhere: python3 -I examples/31_pilot/tests/test_pilot_voice.py"""

import io
import json
import os
import sys
import types
import unittest

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "assets"))

# A stand-in for MLX: arrays are numpy's, and evaluating does nothing.
mlx = types.ModuleType("mlx")
core = types.ModuleType("mlx.core")
core.array = lambda a, dtype=None: np.asarray(a)
core.eval = lambda *a: None
mlx.core = core
sys.modules.setdefault("mlx", mlx)
sys.modules.setdefault("mlx.core", core)

import pilot_voice as pv  # noqa: E402

SPEECH = np.full(pv.FRAME, 0.2, dtype=np.float32)
QUIET = np.zeros(pv.FRAME, dtype=np.float32)


class Vad:
    """Speech is any frame whose first sample isn't 0."""

    def initial_state(self, sample_rate):
        return None

    def feed(self, frame, state, sample_rate):
        return np.array([0.95 if frame[0] != 0 else 0.02]), state


class Stt:
    def __init__(self):
        self.calls = 0

    def generate(self, audio):
        self.calls += 1
        voiced = int(np.sum(np.asarray(audio) != 0)) // pv.FRAME
        return types.SimpleNamespace(text=" ".join(["word"] * max(1, voiced // 10)))


class CarefulStt:
    """A model that takes the names to expect, as Qwen3-ASR and Whisper do."""

    def __init__(self, fails=False, text="Open my DMs with Juan José"):
        self.args = []
        self.fails = fails
        self.text = text

    def generate(self, audio, language=None, hotwords=None, **kwargs):
        self.args.append({"language": language, "hotwords": hotwords})
        if self.fails:
            raise RuntimeError("out of memory")
        return types.SimpleNamespace(text=self.text)


class PromptStt:
    def generate(self, audio, initial_prompt=None):
        return types.SimpleNamespace(text=initial_prompt or "")


class Tts:
    sample_rate = 24000

    def generate(self, text, voice, speed, lang_code):
        yield types.SimpleNamespace(audio=np.full(240, 0.1, dtype=np.float32))


class Stream:
    opened = 0

    def __init__(self, **kw):
        self.kw = kw
        self.running = False
        Stream.opened += 1

    def start(self):
        self.running = True

    def stop(self):
        self.running = False

    def close(self):
        pass


class Sd:
    OutputStream = Stream
    InputStream = Stream


class Events:
    def __init__(self):
        self.lines = []

    def __enter__(self):
        self.old = sys.stdout
        sys.stdout = io.StringIO()
        return self

    def __exit__(self, *a):
        self.lines = [json.loads(l) for l in sys.stdout.getvalue().splitlines()]
        sys.stdout = self.old

    def kinds(self):
        return [e["ev"] for e in self.lines]


def engine(final_stt=None, words=(), **settings):
    s = pv.Settings()
    s.chime = False
    s.speaker = "off"
    for k, v in settings.items():
        setattr(s, k, v)
    return pv.Engine(s, Stt(), Tts(), Vad(), Sd(), final_stt=final_stt, words=words)


def one_turn(e):
    with Events() as ev:
        e.command({"op": "listen", "wait_ms": 4000})
        for _ in range(20):
            e.frame(SPEECH)
        for _ in range(25):
            e.frame(QUIET)
    return ev


def play(e, seconds=0.05):
    """Has the output device take `seconds` of sound."""
    out = np.zeros((int(24000 * seconds), 1), dtype=np.float32)
    e.mouth._fill(out, len(out), None, None)
    return out


class TextTest(unittest.TestCase):
    def test_sentences_keep_punctuation_and_join_short_ones(self):
        self.assertEqual(pv.sentences("Opened it. Here are the results! Anything else?"),
                         ["Opened it. Here are the results!", "Anything else?"])
        self.assertEqual(pv.sentences("No stop at all"), ["No stop at all"])
        self.assertEqual(pv.sentences("  "), [])

    def test_transcripts_lose_marks_for_noise(self):
        self.assertEqual(pv.clean_transcript(" [BLANK_AUDIO] Open Safari. (wind)\n"), "Open Safari.")


class TurnTest(unittest.TestCase):
    def test_words_that_go_on_wait_longer(self):
        self.assertTrue(pv.unfinished("Open"))
        self.assertTrue(pv.unfinished("reply to Juan José and"))
        self.assertFalse(pv.unfinished("Open Brave."))
        self.assertFalse(pv.unfinished("How are you doing?"))
        t = pv.Turn(pv.Settings(), 0)
        for _ in range(5):
            t.push(SPEECH, 0.9)
        t.need_ms = 1600
        ends = [t.push(QUIET, 0.0) for _ in range(60)]
        self.assertEqual(ends.index("end"), 49)  # 50 frames of 32 ms is 1600 ms

    def test_a_turn_starts_with_speech_and_ends_after_silence(self):
        t = pv.Turn(pv.Settings(), 2000)
        what = [t.push(SPEECH, 0.9) for _ in range(3)]
        self.assertEqual(what[-1], "start")
        self.assertEqual(len(t.frames), 3)
        for _ in range(20):
            self.assertIsNone(t.push(SPEECH, 0.9))
        ends = [t.push(QUIET, 0.0) for _ in range(25)]
        self.assertEqual(ends.index("end"), 21)  # 22 frames of 32 ms is 704 ms, over 700

    def test_no_speech_in_time_is_nothing(self):
        t = pv.Turn(pv.Settings(), 320)
        what = [t.push(QUIET, 0.0) for _ in range(10)]
        self.assertEqual(what[-1], "nothing")

    def test_the_early_final_comes_once_as_silence_begins(self):
        t = pv.Turn(pv.Settings(), 0)
        for _ in range(5):
            t.push(SPEECH, 0.9)
        early = []
        for _ in range(10):
            t.push(QUIET, 0.0)
            early.append(t.wants_early_final())
        self.assertEqual(early.count(True), 1)


class BargeTest(unittest.TestCase):
    def test_pilots_own_voice_does_not_interrupt_it(self):
        b = pv.Barge(pv.Settings())
        for ms in range(0, 3000, 32):
            self.assertFalse(b.push(0.05, 0.9, ms))

    def test_a_louder_voice_does(self):
        b = pv.Barge(pv.Settings())
        for ms in range(0, 600, 32):
            b.push(0.02, 0.9, ms)
        hits = [b.push(0.2, 0.95, 600 + i * 32) for i in range(10)]
        self.assertTrue(any(hits))
        self.assertEqual(hits.index(True), 7)


class EngineTest(unittest.TestCase):
    def test_a_listen_gives_partials_then_the_turn(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "listen", "wait_ms": 4000})
            for _ in range(40):
                e.frame(SPEECH)
            for _ in range(25):
                e.frame(QUIET)
        kinds = ev.kinds()
        self.assertEqual(kinds[0], "start")
        self.assertIn("partial", kinds)
        self.assertEqual(kinds[-1], "final")
        self.assertTrue(ev.lines[-1]["text"].startswith("word"))
        self.assertIsNone(e.turn)

    def test_the_turn_uses_the_words_transcribed_as_silence_began(self):
        e = engine(partial_ms=100000)
        with Events():
            e.command({"op": "listen", "wait_ms": 4000})
            for _ in range(20):
                e.frame(SPEECH)
            for _ in range(25):
                e.frame(QUIET)
        self.assertEqual(e.stt.calls, 1)

    def test_speech_is_made_a_sentence_at_a_time_and_played(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "say", "id": 3, "text": "Opened a new tab for you. Anything else?"})
            self.assertEqual(len(e.speech), 2)
            e.speak_next()
            play(e, 0.005)
            for kind, cid in e.mouth.take_events():
                pv.emit(ev=kind, id=cid)
            e.speak_next()
            play(e, 0.05)
            for kind, cid in e.mouth.take_events():
                pv.emit(ev=kind, id=cid)
        self.assertEqual(ev.kinds(), ["sound", "said"])

    def test_hush_drops_what_is_queued(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "say", "id": 1, "text": "One sentence here. And another one after it."})
            e.speak_next()
            e.command({"op": "hush"})
        self.assertEqual(len(e.speech), 0)
        self.assertFalse(e.mouth.busy())
        self.assertEqual(ev.kinds(), ["said"])

    def test_a_listen_while_speaking_waits_for_the_end(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "say", "id": 1, "text": "Done."})
            e.speak_next()
            e.command({"op": "listen", "wait_ms": 3000})
            self.assertIsNone(e.turn)
            play(e, 0.05)
            e.frame(QUIET)
            self.assertIsNotNone(e.turn)
        self.assertEqual(ev.kinds(), [])

    def test_speaking_over_pilot_stops_it_and_starts_a_turn(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "say", "id": 1, "text": "A long reply that goes on for a while."})
            e.speak_next()
            e.mouth.queue(1, np.zeros(24000 * 5, dtype=np.float32), False, True)
            play(e, 0.01)
            e.mouth.playing_since -= 1.0  # a second into the reply
            loud = np.full(pv.FRAME, 0.3, dtype=np.float32)
            for _ in range(10):
                e.frame(loud)
        self.assertIn("barge", ev.kinds())
        self.assertFalse(e.mouth.busy())
        self.assertIsNotNone(e.turn)
        self.assertTrue(e.turn.started)



class HearingTest(unittest.TestCase):
    def test_the_turn_is_heard_by_the_careful_model_told_the_names(self):
        careful = CarefulStt()
        e = engine(final_stt=careful, words=["Slack", "Juan José", "iMessage"])
        ev = one_turn(e)
        self.assertEqual(ev.lines[-1]["ev"], "final")
        self.assertEqual(ev.lines[-1]["text"], "Open my DMs with Juan José")
        self.assertEqual(careful.args[-1], {"language": "en", "hotwords": ["Slack", "Juan José", "iMessage"]})

    def test_the_names_can_change_between_turns(self):
        careful = CarefulStt()
        e = engine(final_stt=careful)
        e.command({"op": "words", "words": ["Messages", " Juan   José ", "messages", ""]})
        one_turn(e)
        self.assertEqual(careful.args[-1]["hotwords"], ["Messages", "Juan José"])

    def test_partials_stay_with_the_fast_model(self):
        careful = CarefulStt()
        e = engine(final_stt=careful)
        ev = one_turn(e)
        self.assertIn("partial", ev.kinds())
        self.assertGreater(e.stt.calls, 0)
        self.assertEqual(len(careful.args), 1)

    def test_when_the_careful_model_fails_the_fast_one_is_used(self):
        e = engine(final_stt=CarefulStt(fails=True))
        ev = one_turn(e)
        self.assertIn("warn", ev.kinds())
        self.assertEqual(ev.lines[-1]["ev"], "final")
        self.assertTrue(ev.lines[-1]["text"].startswith("word"))

    def test_the_names_read_back_are_not_taken_as_what_was_said(self):
        e = engine(final_stt=CarefulStt(text="Slack Juan José iMessage"), words=["Slack", "Juan José", "iMessage"])
        ev = one_turn(e)
        self.assertEqual(ev.lines[-1]["ev"], "final")
        self.assertTrue(ev.lines[-1]["text"].startswith("word"))
        self.assertTrue(pv.echoes_names("Slack, Juan José and iMessage.", ["Slack", "Juan José", "iMessage"]))
        self.assertFalse(pv.echoes_names("Open Slack.", ["Slack", "Juan José", "iMessage"]))

    def test_models_without_hotwords_get_a_prompt_or_nothing(self):
        self.assertEqual(pv.bias_args(PromptStt().generate, ["Slack", "Notes"], "en"), {"initial_prompt": "Slack, Notes."})
        self.assertEqual(pv.bias_args(Stt().generate, ["Slack"], "en"), {})

    def test_names_are_capped(self):
        many = [f"name {i}" for i in range(500)]
        self.assertEqual(len(pv.clean_words(many)), pv.MOST_WORDS)
        self.assertEqual(pv.clean_words(["x" * 60, "Notes"]), ["Notes"])

    def test_arguments_set_settings_and_pass_the_rest_on(self):
        s, extra = pv.parse_args(["--final-stt", "", "--end-ms", "600", "--compare", "a.wav", "--words", "Slack"])
        self.assertEqual(s.final_stt, "")
        self.assertEqual(s.end_ms, 600)
        self.assertEqual(extra, {"compare": "a.wav", "words": "Slack"})



class MicTest(unittest.TestCase):
    def test_the_microphone_is_closed_until_a_call_listens(self):
        e = engine()
        self.assertIsNone(e.mic_stream)
        with Events():
            e.command({"op": "listen", "wait_ms": 4000})
        self.assertTrue(e.mic_stream.running)

    def test_ending_a_call_closes_the_microphone_and_drops_the_turn(self):
        e = engine()
        with Events():
            e.command({"op": "listen", "wait_ms": 4000})
            e.frame(SPEECH)
        stream = e.mic_stream
        e.mic.put(SPEECH)
        e.command({"op": "mic", "on": False})
        self.assertIsNone(e.mic_stream)
        self.assertFalse(stream.running)
        self.assertIsNone(e.turn)
        self.assertTrue(e.mic.empty())

    def test_mic_always_keeps_it_open(self):
        e = engine(mic_always=True)
        self.assertIsNotNone(e.mic_stream)
        e.command({"op": "mic", "on": False})
        self.assertIsNotNone(e.mic_stream)


class FakeSpeaker:
    """Embeddings from the turn's loudness: 0.2 is the user's voice, anything else isn't."""

    def __init__(self, known=True):
        self.print = pv.Voiceprint(1)
        if known:
            self.print.add([1.0, 0.0])
        self.learned = []

    def ready(self):
        return True

    def embed(self, audio):
        loud = float(np.max(np.abs(audio)))
        return np.array([1.0, 0.0] if abs(loud - 0.2) < 0.01 else [0.0, 1.0], dtype=np.float32)

    def learn(self, e):
        self.learned.append(e)
        self.print.add(e)

    def forget(self):
        self.print = pv.Voiceprint(1)


class FakePlaying:
    def __init__(self, apps=()):
        self.apps = list(apps)

    def now(self):
        return self.apps


def long_turn(e, frame, voiced=40):
    with Events() as ev:
        e.command({"op": "listen", "wait_ms": 4000})
        for _ in range(voiced):
            e.frame(frame)
        for _ in range(25):
            e.frame(QUIET)
    return ev


class VoiceTest(unittest.TestCase):
    def test_a_voiceprint_learns_and_scores(self):
        vp = pv.Voiceprint(2)
        self.assertFalse(vp.known())
        vp.add([1.0, 0.1])
        vp.add([0.9, 0.0])
        self.assertTrue(vp.known())
        self.assertGreater(vp.score([1.0, 0.05]), 0.9)
        self.assertLess(vp.score([0.0, 1.0]), 0.2)
        again = pv.Voiceprint.from_array(vp.to_array(), 2)
        self.assertEqual(again.turns, 2)
        self.assertAlmostEqual(again.score([1.0, 0.0]), vp.score([1.0, 0.0]), places=5)

    def test_the_bar_is_higher_while_other_sound_plays(self):
        self.assertTrue(pv.judge(0.4, True, 0.35, 2000, False)[0])
        self.assertFalse(pv.judge(0.4, True, 0.35, 2000, True)[0])
        # Not known yet: everything passes.
        self.assertTrue(pv.judge(-1.0, False, 0.35, 2000, True)[0])
        self.assertTrue(pv.judge(0.25, True, 0.35, 2000, False)[0])
        # A short turn gets the benefit of the doubt, but not a plainly different voice.
        self.assertTrue(pv.judge(0.25, True, 0.35, 500, False)[0])
        self.assertFalse(pv.judge(0.0, True, 0.35, 500, False)[0])

    def test_another_voice_is_ignored_and_listening_goes_on(self):
        e = engine()
        e.speaker = FakeSpeaker()
        e.playing = FakePlaying(["YouTube"])
        ev = long_turn(e, np.full(pv.FRAME, 0.4, dtype=np.float32))
        self.assertIn("ignored", ev.kinds())
        self.assertNotIn("final", ev.kinds())
        ignored = [l for l in ev.lines if l["ev"] == "ignored"][0]
        self.assertEqual(ignored["playing"], ["YouTube"])
        self.assertIsNotNone(e.turn)
        self.assertFalse(e.turn.started)

    def test_the_users_voice_passes_and_says_what_was_playing(self):
        e = engine()
        e.speaker = FakeSpeaker()
        e.playing = FakePlaying(["Music"])
        ev = long_turn(e, SPEECH)
        final = ev.lines[-1]
        self.assertEqual(final["ev"], "final")
        self.assertEqual(final["playing"], ["Music"])
        self.assertGreater(final["voice"], 0.9)

    def test_mine_learns_only_from_a_turn_with_no_other_sound(self):
        e = engine()
        e.speaker = FakeSpeaker(known=False)
        e.playing = FakePlaying(["Music"])
        long_turn(e, SPEECH)
        e.command({"op": "mine"})
        self.assertEqual(e.speaker.learned, [])
        e.playing = FakePlaying()
        long_turn(e, SPEECH)
        e.command({"op": "mine"})
        self.assertEqual(len(e.speaker.learned), 1)
        e.command({"op": "mine"})  # once per turn
        self.assertEqual(len(e.speaker.learned), 1)

    def test_a_turn_already_started_is_kept_by_the_next_listen(self):
        e = engine()
        with Events():
            e.command({"op": "listen", "wait_ms": 0})
            for _ in range(5):
                e.frame(SPEECH)
            started = e.turn
            self.assertTrue(started.started)
            e.command({"op": "listen", "wait_ms": 8000})
        self.assertIs(e.turn, started)

    def test_a_watch_waits_as_long_as_it_takes(self):
        e = engine()
        with Events() as ev:
            e.command({"op": "listen", "wait_ms": 0})
            for _ in range(500):
                e.frame(QUIET)
        self.assertEqual(ev.kinds(), [])
        self.assertIsNotNone(e.turn)

    def test_app_names_come_from_their_processes(self):
        self.assertEqual(pv.app_name("Brave Browser Helper (Renderer)"), "Brave Browser")
        self.assertEqual(pv.app_name("com.apple.WebKit.GPU"), "Safari")
        self.assertEqual(pv.app_name("Spotify"), "Spotify")


if __name__ == "__main__":
    unittest.main()
