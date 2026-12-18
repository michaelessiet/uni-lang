#!/usr/bin/env python3
"""Pilot's own MLX server: one model, one user, as quick to the first word as it can be.

An OpenAI-compatible server (`/v1/models`, `/v1/chat/completions`, streamed or not) made for
how Pilot talks to its model: the same long system prompt every time, then a screen and a
command, and an answer read as it streams. What it does for that:

- No scheduler and no batching: one request at a time, straight to the model, so nothing
  waits in a queue and decode runs at the single-stream speed.
- The system prompt's state is kept. Pilot's prompts all start with it, so after the first
  command only the screen and the command are read (prefill), never the 2,000 tokens before
  them. Models with recurrent layers (Qwen4's linear attention) can't be trimmed back to a
  shared prefix, so a checkpoint is taken exactly at the system prompt's end, as oMLX and
  Splash do with their prefix caches; and the model reads that prompt once when it loads
  (`--warm`), so even the first command is warm.
- Greedy decoding, thinking off unless asked for, the model's weights wired in memory, and
  a large prefill step.
- MTP (`--mtp`): the model's own multi-token-prediction head drafts the next tokens, and
  each step checks several at once, when the checkpoint has that head.

Models load with mlx-vlm when it knows them (Qwen4 is there, not yet in mlx-lm), else with
mlx-lm. It needs a Python with `mlx-lm` and `mlx-vlm`: see Pilot's README.

Ideas from oMLX (github.com/jundot/omlx) and Splash (github.com/incoai/splash), both
Apache-2.0: the prefix cache with checkpoints for recurrent state, warming, and the usage
numbers streamed at the end. No code is copied from them. Prefix caching and MTP for mlx-vlm
models come from mlx-vlm's own APC and speculative decoding (MIT).

Each response's `usage` has the token counts, how many prompt tokens came from the cache
(`prompt_tokens_details.cached_tokens`), and `pilot`: time to first token, prefill and
decode speed, for Pilot's `--bench`.
"""

import sys

# `--log file`: everything this server says, and why it stopped, goes there. Set first, so that
# a missing package is written down too.
if "--log" in sys.argv[:-1]:
    sys.stderr = open(sys.argv[sys.argv.index("--log") + 1], "w", buffering=1)

import argparse
import hashlib
import json
import os
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import mlx.core as mx


def log(*parts):
    print(time.strftime("%H:%M:%S"), *parts, file=sys.stderr, flush=True)


def model_type(path):
    try:
        with open(os.path.join(path, "config.json")) as f:
            return json.load(f).get("model_type", "")
    except OSError:
        return ""


def knows(package, kind):
    """Whether `package` (mlx_lm or mlx_vlm) has a model of this type."""
    if not kind:
        return False
    try:
        import importlib

        importlib.import_module(f"{package}.models.{kind}")
        return True
    except Exception:
        return False


def wire_memory():
    """Keeps the weights resident: the most Metal recommends, as mlx-lm's generate does."""
    try:
        if mx.metal.is_available():
            limit = mx.device_info()["max_recommended_working_set_size"]
            mx.set_wired_limit(limit)
            return limit
    except Exception:
        pass
    return 0


class Stats:
    """One request's timing: when it came, when the first token was out, and the counts."""

    def __init__(self, prompt_tokens):
        self.began = time.perf_counter()
        self.first = None
        self.last = None
        self.prompt_tokens = prompt_tokens
        self.cached = 0
        self.tokens = 0
        self.drafted = 0

    def token(self):
        now = time.perf_counter()
        if self.first is None:
            self.first = now
        self.last = now
        self.tokens += 1

    def usage(self):
        ttft = (self.first - self.began) if self.first else 0.0
        decode = (self.last - self.first) if self.first and self.last else 0.0
        read = self.prompt_tokens - self.cached
        return {
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.tokens,
            "total_tokens": self.prompt_tokens + self.tokens,
            "prompt_tokens_details": {"cached_tokens": self.cached},
            "pilot": {
                "ttft_ms": round(ttft * 1000, 1),
                "prefill_tokens": read,
                "prefill_tps": round(read / ttft, 1) if ttft > 0 else 0.0,
                "decode_tps": round((self.tokens - 1) / decode, 1) if decode > 0 else 0.0,
                "drafted_accepted": self.drafted,
            },
        }


class Engine:
    """The model and what is kept between requests. Only one request runs at a time."""

    def __init__(self, args):
        self.args = args
        self.lock = threading.Lock()
        self.path = os.path.expanduser(args.model)
        self.name = args.name or os.path.basename(self.path.rstrip("/"))
        self.kind = model_type(self.path)
        # mlx-lm for the text models it knows, mlx-vlm for the rest (Qwen4 is only there).
        self.vlm = args.loader == "vlm" or (args.loader == "auto" and not knows("mlx_lm", self.kind) and knows("mlx_vlm", self.kind))
        self.draft = None
        self.mtp_note = ""
        began = time.perf_counter()
        if self.vlm:
            self.load_vlm()
        else:
            self.load_lm()
        self.wired = wire_memory()
        log(f"loaded {self.name} ({self.kind or 'unknown type'}, with {'mlx-vlm' if self.vlm else 'mlx-lm'}) in {time.perf_counter() - began:.1f} s")
        if self.mtp_note:
            log(self.mtp_note)
        self.system_seen = set()

    # ---- Loading

    def load_lm(self):
        from mlx_lm import load
        from mlx_lm.models.cache import LRUPromptCache

        self.model, self.tokenizer = load(self.path)
        self.cache = LRUPromptCache(max_size=self.args.cache_entries)
        if self.args.draft_model:
            from mlx_lm import load as load_draft

            self.draft, _ = load_draft(os.path.expanduser(self.args.draft_model))
        elif self.args.mtp:
            self.mtp_note = "MTP: mlx-lm has no MTP for this model; give --draft-model for speculative decoding"

    def load_vlm(self):
        from mlx_vlm import load

        self.model, self.processor = load(self.path)
        self.tokenizer = getattr(self.processor, "tokenizer", self.processor)
        # The prefix cache, in memory only: Pilot's prompts share their start, and a checkpoint
        # at its end is what lets recurrent layers skip it.
        self.apc = None
        try:
            from mlx_vlm import apc

            self.apc = apc.from_env(
                model_namespace=self.name,
                overrides={
                    "enabled": True,
                    "disk_enabled": False,
                    "checkpoint_entries": self.args.cache_entries,
                    # Room for several screens beside the system prompt, so a new one doesn't
                    # push it out.
                    "num_blocks": max(256, self.args.cache_tokens // 16),
                    "block_size": 16,
                    # A checkpoint every 1,024 tokens of a long prompt, so a follow-up on the
                    # same screen reads little more than its command.
                    "checkpoint_interval_tokens": self.args.checkpoint_every,
                },
            )
        except Exception as e:
            log(f"no prefix cache: this mlx-vlm has none ({e}); every prompt is read whole")
        if self.args.mtp or self.args.draft_model:
            try:
                from mlx_vlm.speculative.drafters import load_drafter

                where = os.path.expanduser(self.args.draft_model) if self.args.draft_model else self.path
                self.draft, self.draft_kind = load_drafter(where, kind=None if self.args.draft_model else "mtp")
                self.mtp_note = f"MTP: on ({self.draft_kind})"
            except Exception as e:
                self.draft = None
                self.mtp_note = f"MTP: off, this checkpoint has no MTP head that mlx-vlm can load ({e})"

    # ---- Prompts

    def render(self, messages, thinking, generation=True):
        kwargs = {"add_generation_prompt": generation, "tokenize": False}
        if thinking is not None:
            kwargs["enable_thinking"] = thinking
        try:
            return self.tokenizer.apply_chat_template(messages, **kwargs)
        except TypeError:
            kwargs.pop("enable_thinking", None)
            return self.tokenizer.apply_chat_template(messages, **kwargs)

    def encode(self, text):
        return self.tokenizer.encode(text, add_special_tokens=False)

    def system_prefix(self, messages, thinking):
        """The text of the system message alone, when it is where every prompt starts."""
        if not messages or messages[0].get("role") != "system":
            return ""
        return self.render(messages[:1], thinking, generation=False)

    # ---- Generation

    def generate(self, messages, max_tokens, thinking, on_text):
        """Runs one request, giving each piece of text to `on_text`; returns (Stats, finish)."""
        with self.lock:
            prompt = self.render(messages, thinking)
            prefix = self.system_prefix(messages, thinking)
            if not prompt.startswith(prefix):
                prefix = ""
            if self.vlm:
                return self.generate_vlm(prompt, prefix, max_tokens, on_text)
            return self.generate_lm(prompt, prefix, max_tokens, on_text)

    def warm(self, messages, thinking):
        """Reads the system prompt now, so that the first command finds it cached."""
        prefix = self.system_prefix(messages, thinking)
        if not prefix:
            return
        began = time.perf_counter()
        with self.lock:
            if self.vlm:
                self.vlm_prime(prefix)
                self.system_seen.add(hashlib.sha1(prefix.encode()).hexdigest())
            else:
                tokens = self.encode(prefix)
                self.lm_prime(tokens, len(tokens))
        log(f"warmed the system prompt in {time.perf_counter() - began:.2f} s")

    # mlx-lm

    def lm_prime(self, tokens, upto):
        """Makes sure the cache holds a checkpoint for `tokens[:upto]`."""
        from mlx_lm.models.cache import make_prompt_cache

        key = tokens[:upto]
        cache, rest = self.cache.fetch_nearest_cache(self.name, key)
        if cache is not None and not rest:
            return
        if cache is None:
            cache = make_prompt_cache(self.model)
            if self.draft is not None:
                cache += make_prompt_cache(self.draft)
            rest = key
        step = self.args.prefill_step
        n_model = len(make_prompt_cache(self.model)) if self.draft is not None else len(cache)
        for i in range(0, len(rest), step):
            chunk = mx.array(rest[i : i + step])[None]
            self.model(chunk, cache=cache[:n_model])
            if self.draft is not None:
                self.draft(chunk, cache=cache[n_model:])
            mx.eval([c.state for c in cache])
        self.cache.insert_cache(self.name, list(key), cache, cache_type="system")

    def generate_lm(self, prompt, prefix, max_tokens, on_text):
        from mlx_lm import stream_generate
        from mlx_lm.models.cache import make_prompt_cache
        from mlx_lm.sample_utils import make_sampler

        tokens = self.encode(prompt)
        stats = Stats(len(tokens))
        if prefix:
            b = len(self.encode(prefix))
            # Only a real prefix, with at least one token after it to start from.
            if 16 <= b < len(tokens) and tokens[:b] == self.encode(prefix):
                self.lm_prime(tokens, b)
        from mlx_lm.models.cache import can_trim_prompt_cache, trim_prompt_cache

        cache, rest = self.cache.fetch_nearest_cache(self.name, tokens)
        if cache is not None and not rest:
            # The whole prompt is cached, but generation starts from its last token.
            if can_trim_prompt_cache(cache):
                trim_prompt_cache(cache, 1)
                rest = tokens[-1:]
            else:
                cache = None
        if cache is None:
            cache = make_prompt_cache(self.model)
            if self.draft is not None:
                cache += make_prompt_cache(self.draft)
            rest = tokens
        stats.cached = len(tokens) - len(rest)
        finish = "length"
        out = list(tokens)
        kwargs = {"sampler": make_sampler(temp=0.0), "prompt_cache": cache, "prefill_step_size": self.args.prefill_step}
        if self.draft is not None:
            kwargs["draft_model"] = self.draft
            kwargs["num_draft_tokens"] = self.args.draft_tokens
        for g in stream_generate(self.model, self.tokenizer, rest, max_tokens=max_tokens, **kwargs):
            stats.token()
            if getattr(g, "from_draft", False):
                stats.drafted += 1
            out.append(g.token)
            if g.text:
                on_text(g.text)
            if g.finish_reason:
                finish = g.finish_reason
                break
        self.cache.insert_cache(self.name, out, cache)
        return stats, finish

    # mlx-vlm

    def vlm_prime(self, prefix):
        """Reads `prefix` into the cache; returns how many of its tokens it read."""
        from mlx_vlm import stream_generate

        if self.apc is None:
            return 0
        g = None
        for g in stream_generate(self.model, self.processor, prefix, max_tokens=1, temperature=0.0, apc_manager=self.apc, prefill_step_size=self.args.prefill_step):
            pass
        return (g.prompt_tokens - g.cached_tokens) if g is not None else 0

    def generate_vlm(self, prompt, prefix, max_tokens, on_text):
        from mlx_vlm import stream_generate

        primed = 0
        if prefix and len(prefix) >= 64:
            h = hashlib.sha1(prefix.encode()).hexdigest()
            if h not in self.system_seen:
                # The first time this system prompt is seen, its end is checkpointed on its
                # own: a recurrent state can only be restored where one was kept.
                primed = self.vlm_prime(prefix)
                self.system_seen.add(h)
        stats = Stats(0)
        finish = "length"
        kwargs = {"temperature": 0.0, "prefill_step_size": self.args.prefill_step}
        if self.apc is not None:
            kwargs["apc_manager"] = self.apc
        if self.draft is not None:
            kwargs["draft_model"] = self.draft
            kwargs["draft_kind"] = self.draft_kind
        for g in stream_generate(self.model, self.processor, prompt, max_tokens=max_tokens, **kwargs):
            if g.prompt_tokens:
                stats.prompt_tokens = g.prompt_tokens
            if g.cached_tokens:
                # What this request read itself, to checkpoint the system prompt, isn't cached.
                stats.cached = max(0, g.cached_tokens - primed)
            # The count, not the results: a step with MTP gives several tokens, and the last
            # result repeats the final token as a summary.
            while stats.tokens < g.generation_tokens:
                stats.token()
            if g.text:
                on_text(g.text)
            if g.finish_reason:
                finish = g.finish_reason
                break
        if stats.tokens >= max_tokens:
            finish = "length"
        return stats, finish


# ---- HTTP


class Handler(BaseHTTPRequestHandler):
    engine: Engine = None
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        pass

    def send_json(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        e = self.engine
        if self.path.rstrip("/") in ("/v1/models", "/models"):
            self.send_json(200, {"object": "list", "data": [{"id": e.name, "object": "model", "owned_by": "pilot", "path": e.path, "mtp": e.draft is not None, "mtp_note": e.mtp_note}]})
        elif self.path.rstrip("/") in ("/health", "/v1/health"):
            self.send_json(200, {"ok": True, "model": e.name})
        else:
            self.send_json(404, {"error": {"message": f"no {self.path} here"}})

    def do_POST(self):
        e = self.engine
        try:
            n = int(self.headers.get("Content-Length", "0"))
            body = json.loads(self.rfile.read(n) or b"{}")
        except Exception as err:
            return self.send_json(400, {"error": {"message": f"bad request: {err}"}})
        path = self.path.rstrip("/")
        if path == "/pilot/quit":
            # Pilot stops a server an earlier run of it started.
            self.send_json(200, {"ok": True})
            threading.Thread(target=self.server.shutdown, daemon=True).start()
            return
        if path == "/pilot/warm":
            e.warm(body.get("messages", []), thinking(body))
            return self.send_json(200, {"ok": True})
        if path not in ("/v1/chat/completions", "/chat/completions"):
            return self.send_json(404, {"error": {"message": f"no {self.path} here"}})
        messages = body.get("messages") or []
        max_tokens = int(body.get("max_tokens") or body.get("max_completion_tokens") or e.args.max_tokens)
        stream = bool(body.get("stream"))
        rid = "chatcmpl-" + uuid.uuid4().hex[:20]
        created = int(time.time())

        def chunk(delta, finish=None, usage=None):
            c = {"id": rid, "object": "chat.completion.chunk", "created": created, "model": e.name, "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            if usage is not None:
                c["choices"] = []
                c["usage"] = usage
            return c

        if stream:
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True

            def send(obj):
                self.wfile.write(b"data: " + json.dumps(obj).encode() + b"\n\n")
                self.wfile.flush()

            send(chunk({"role": "assistant", "content": ""}))
            try:
                stats, finish = e.generate(messages, max_tokens, thinking(body), lambda t: send(chunk({"content": t})))
                send(chunk({}, finish))
                if (body.get("stream_options") or {}).get("include_usage", True):
                    send(chunk({}, usage=stats.usage()))
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                pass
            except Exception as err:
                log(f"error: {err}")
                try:
                    send({"error": {"message": str(err)}})
                except Exception:
                    pass
            return
        parts = []
        try:
            stats, finish = e.generate(messages, max_tokens, thinking(body), parts.append)
        except Exception as err:
            log(f"error: {err}")
            return self.send_json(500, {"error": {"message": str(err)}})
        self.send_json(200, {
            "id": rid,
            "object": "chat.completion",
            "created": created,
            "model": e.name,
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "".join(parts)}, "finish_reason": finish}],
            "usage": stats.usage(),
        })


def thinking(body):
    """Thinking is off unless the request turns it on, as LM Studio's and oMLX's switches do."""
    kw = body.get("chat_template_kwargs") or {}
    if "enable_thinking" in kw:
        return bool(kw["enable_thinking"])
    effort = body.get("reasoning_effort")
    if effort is not None:
        return effort not in ("none", "off", "minimal")
    return False


def main():
    p = argparse.ArgumentParser(description="Pilot's own MLX server")
    p.add_argument("--model", required=True, help="the model's folder")
    p.add_argument("--name", default="", help="the name /v1/models gives (default: the folder's)")
    p.add_argument("--host", default="127.0.0.1")
    p.add_argument("--port", type=int, default=8090)
    p.add_argument("--loader", choices=["auto", "lm", "vlm"], default="auto")
    p.add_argument("--mtp", action="store_true", help="draft with the model's MTP head")
    p.add_argument("--draft-model", default="", help="a draft model for speculative decoding")
    p.add_argument("--draft-tokens", type=int, default=3)
    p.add_argument("--prefill-step", type=int, default=2048)
    p.add_argument("--max-tokens", type=int, default=1024)
    p.add_argument("--cache-entries", type=int, default=16, help="checkpoints kept for models with recurrent layers")
    p.add_argument("--checkpoint-every", type=int, default=1024, help="tokens between checkpoints in a long prompt")
    p.add_argument("--cache-tokens", type=int, default=32768, help="prompt tokens the cache holds")
    p.add_argument("--warm", default="", help="a JSON file of messages whose system prompt is read at start")
    p.add_argument("--log", default="", help="where to write what the server says")
    args = p.parse_args()
    Handler.engine = Engine(args)
    if args.warm and os.path.exists(args.warm):
        try:
            with open(args.warm) as f:
                Handler.engine.warm(json.load(f), False)
        except Exception as err:
            log(f"warming failed: {err}")
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    server.daemon_threads = True
    log(f"ready on http://{args.host}:{args.port}/v1")
    print(f"ready http://{args.host}:{args.port}/v1", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
