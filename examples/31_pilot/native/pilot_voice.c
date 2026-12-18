/* Pilot's voice, the native part: the microphone and the speaker, and the speech models, run
 * with sherpa-onnx in this process. Nothing here decides anything; `pilot/engine.uni` does,
 * a frame at a time, and calls these functions.
 *
 * sherpa-onnx is not linked: its library is downloaded with the models on first launch, and
 * opened with dlopen by `pv_load`, so Pilot builds and runs without it. Its header, vendored
 * in `native/sherpa-onnx` (Apache-2.0, from sherpa-onnx v1.13.8), gives the structs.
 *
 * The audio: 16 kHz mono from the microphone, in frames of 512 samples (32 ms, Silero's
 * window), kept in a ring until the engine takes them; and Kokoro's 24 kHz mono to the speaker,
 * from a queue of chunks, each with the number of the `say` it belongs to, so the engine knows
 * when each starts to sound and when it has been played to the end. On macOS both are Audio
 * Queues; elsewhere there is no device: `pv_feed` gives the microphone samples, and a thread
 * plays the speaker's queue to nowhere at real speed (for tests).
 */
#include <dlfcn.h>
#include <math.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
#include "sherpa-onnx/c-api/c-api.h"

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreGraphics/CoreGraphics.h>
#include <libproc.h>
#include <sys/sysctl.h>
#endif

#define MIC_RATE 16000
#define FRAME 512
#define PREROLL 16
#define RING (MIC_RATE * 60)

/* ---- sherpa-onnx, opened at run time */

#define FN(name) static __typeof__(&name) p_##name
FN(SherpaOnnxCreateVoiceActivityDetector);
FN(SherpaOnnxDestroyVoiceActivityDetector);
FN(SherpaOnnxVoiceActivityDetectorAcceptWaveform);
FN(SherpaOnnxVoiceActivityDetectorDetected);
FN(SherpaOnnxVoiceActivityDetectorClear);
FN(SherpaOnnxVoiceActivityDetectorReset);
FN(SherpaOnnxCreateOfflineRecognizer);
FN(SherpaOnnxDestroyOfflineRecognizer);
FN(SherpaOnnxCreateOfflineStream);
FN(SherpaOnnxDestroyOfflineStream);
FN(SherpaOnnxAcceptWaveformOffline);
FN(SherpaOnnxOfflineStreamSetOption);
FN(SherpaOnnxDecodeOfflineStream);
FN(SherpaOnnxGetOfflineStreamResult);
FN(SherpaOnnxDestroyOfflineRecognizerResult);
FN(SherpaOnnxCreateOfflineTts);
FN(SherpaOnnxDestroyOfflineTts);
FN(SherpaOnnxOfflineTtsSampleRate);
FN(SherpaOnnxOfflineTtsNumSpeakers);
FN(SherpaOnnxOfflineTtsGenerate);
FN(SherpaOnnxDestroyOfflineTtsGeneratedAudio);
FN(SherpaOnnxCreateSpeakerEmbeddingExtractor);
FN(SherpaOnnxDestroySpeakerEmbeddingExtractor);
FN(SherpaOnnxSpeakerEmbeddingExtractorDim);
FN(SherpaOnnxSpeakerEmbeddingExtractorCreateStream);
FN(SherpaOnnxSpeakerEmbeddingExtractorIsReady);
FN(SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding);
FN(SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding);
FN(SherpaOnnxOnlineStreamAcceptWaveform);
FN(SherpaOnnxOnlineStreamInputFinished);
FN(SherpaOnnxDestroyOnlineStream);
FN(SherpaOnnxReadWave);
FN(SherpaOnnxFreeWave);
FN(SherpaOnnxGetVersionStr);
FN(SherpaOnnxCreateOnlineRecognizer);
FN(SherpaOnnxDestroyOnlineRecognizer);
FN(SherpaOnnxCreateOnlineStream);
FN(SherpaOnnxIsOnlineStreamReady);
FN(SherpaOnnxDecodeOnlineStream);
FN(SherpaOnnxGetOnlineStreamResult);
FN(SherpaOnnxDestroyOnlineRecognizerResult);

static void *lib;
static char error_text[512];

static void set_error(const char *fmt, const char *a) {
    snprintf(error_text, sizeof error_text, fmt, a ? a : "");
}

/* The last error, copied into `out`; its length. */
int64_t pv_error(char *out, int64_t cap) {
    int64_t n = (int64_t)strlen(error_text);
    if (n > cap) n = cap;
    memcpy(out, error_text, (size_t)n);
    return n;
}

#define LOAD(name)                                          \
    p_##name = (__typeof__(p_##name))dlsym(lib, #name);     \
    if (!p_##name) {                                        \
        set_error("sherpa-onnx has no %s", #name);          \
        return 0;                                           \
    }

/* Opens sherpa-onnx's C library at `path`; 1 when it and every function Pilot uses are there. */
int32_t pv_load(const char *path) {
    if (lib) return 1;
    lib = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        const char *e = dlerror();
        set_error("can't open sherpa-onnx: %s", e ? e : path);
        return 0;
    }
    LOAD(SherpaOnnxCreateVoiceActivityDetector);
    LOAD(SherpaOnnxDestroyVoiceActivityDetector);
    LOAD(SherpaOnnxVoiceActivityDetectorAcceptWaveform);
    LOAD(SherpaOnnxVoiceActivityDetectorDetected);
    LOAD(SherpaOnnxVoiceActivityDetectorClear);
    LOAD(SherpaOnnxVoiceActivityDetectorReset);
    LOAD(SherpaOnnxCreateOfflineRecognizer);
    LOAD(SherpaOnnxDestroyOfflineRecognizer);
    LOAD(SherpaOnnxCreateOfflineStream);
    LOAD(SherpaOnnxDestroyOfflineStream);
    LOAD(SherpaOnnxAcceptWaveformOffline);
    LOAD(SherpaOnnxOfflineStreamSetOption);
    LOAD(SherpaOnnxDecodeOfflineStream);
    LOAD(SherpaOnnxGetOfflineStreamResult);
    LOAD(SherpaOnnxDestroyOfflineRecognizerResult);
    LOAD(SherpaOnnxCreateOfflineTts);
    LOAD(SherpaOnnxDestroyOfflineTts);
    LOAD(SherpaOnnxOfflineTtsSampleRate);
    LOAD(SherpaOnnxOfflineTtsNumSpeakers);
    LOAD(SherpaOnnxOfflineTtsGenerate);
    LOAD(SherpaOnnxDestroyOfflineTtsGeneratedAudio);
    LOAD(SherpaOnnxCreateSpeakerEmbeddingExtractor);
    LOAD(SherpaOnnxDestroySpeakerEmbeddingExtractor);
    LOAD(SherpaOnnxSpeakerEmbeddingExtractorDim);
    LOAD(SherpaOnnxSpeakerEmbeddingExtractorCreateStream);
    LOAD(SherpaOnnxSpeakerEmbeddingExtractorIsReady);
    LOAD(SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding);
    LOAD(SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding);
    LOAD(SherpaOnnxOnlineStreamAcceptWaveform);
    LOAD(SherpaOnnxOnlineStreamInputFinished);
    LOAD(SherpaOnnxDestroyOnlineStream);
    LOAD(SherpaOnnxReadWave);
    LOAD(SherpaOnnxFreeWave);
    LOAD(SherpaOnnxGetVersionStr);
    LOAD(SherpaOnnxCreateOnlineRecognizer);
    LOAD(SherpaOnnxDestroyOnlineRecognizer);
    LOAD(SherpaOnnxCreateOnlineStream);
    LOAD(SherpaOnnxIsOnlineStreamReady);
    LOAD(SherpaOnnxDecodeOnlineStream);
    LOAD(SherpaOnnxGetOnlineStreamResult);
    LOAD(SherpaOnnxDestroyOnlineRecognizerResult);
    return 1;
}

/* sherpa-onnx's version, such as "1.13.8"; its length. */
int64_t pv_version(char *out, int64_t cap) {
    if (!lib) return 0;
    const char *v = p_SherpaOnnxGetVersionStr();
    int64_t n = (int64_t)strlen(v);
    if (n > cap) n = cap;
    memcpy(out, v, (size_t)n);
    return n;
}

static double now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000.0 + t.tv_nsec / 1e6;
}

static char *join(const char *dir, const char *name) {
    size_t n = strlen(dir) + strlen(name) + 2;
    char *p = malloc(n);
    snprintf(p, n, "%s/%s", dir, name);
    return p;
}

static int exists(const char *path) {
    return access(path, R_OK) == 0;
}

/* ---- The models */

static const SherpaOnnxVoiceActivityDetector *vad_turn, *vad_barge;
static const SherpaOnnxOfflineRecognizer *fast, *careful;
/* The streaming model (Nemotron), when it loaded: it hears the turn as it is said, a chunk at a
   time, in place of the fast model. */
static const SherpaOnnxOnlineRecognizer *live;
static int careful_takes_words;
static const SherpaOnnxOfflineTts *tts;
static int tts_rate = 24000;
static const SherpaOnnxSpeakerEmbeddingExtractor *speaker;

static const SherpaOnnxVoiceActivityDetector *make_vad(const char *model, float threshold) {
    SherpaOnnxVadModelConfig c;
    memset(&c, 0, sizeof c);
    c.silero_vad.model = model;
    c.silero_vad.threshold = threshold;
    /* The engine counts frames itself: these only keep sherpa's own smoothing short, so that
       `Detected` follows each 32 ms frame. */
    c.silero_vad.min_silence_duration = 0.03f;
    c.silero_vad.min_speech_duration = 0.0f;
    c.silero_vad.max_speech_duration = 600.0f;
    c.silero_vad.window_size = FRAME;
    c.sample_rate = MIC_RATE;
    c.num_threads = 1;
    c.provider = "cpu";
    return p_SherpaOnnxCreateVoiceActivityDetector(&c, 30.0f);
}

/* Silero, twice: one decides when the user speaks (`threshold`), the other, surer, whether
   they speak over Pilot (`barge`). */
int32_t pv_vad(const char *model, double threshold, double barge) {
    if (!lib) return 0;
    if (!exists(model)) {
        set_error("there is no %s", model);
        return 0;
    }
    vad_turn = make_vad(model, (float)threshold);
    vad_barge = make_vad(model, (float)barge);
    if (!vad_turn || !vad_barge) {
        set_error("Silero didn't load from %s", model);
        return 0;
    }
    return 1;
}

/* The fast model, for the words as they are said: Parakeet (NeMo TDT), from its folder. */
int32_t pv_fast(const char *dir, int32_t threads) {
    if (!lib) return 0;
    SherpaOnnxOfflineRecognizerConfig c;
    memset(&c, 0, sizeof c);
    char *enc = join(dir, "encoder.int8.onnx"), *dec = join(dir, "decoder.int8.onnx"),
         *joi = join(dir, "joiner.int8.onnx"), *tok = join(dir, "tokens.txt");
    c.feat_config.sample_rate = MIC_RATE;
    c.feat_config.feature_dim = 80;
    c.decoding_method = "greedy_search";
    c.model_config.transducer.encoder = enc;
    c.model_config.transducer.decoder = dec;
    c.model_config.transducer.joiner = joi;
    c.model_config.tokens = tok;
    c.model_config.model_type = "nemo_transducer";
    c.model_config.num_threads = threads;
    c.model_config.provider = "cpu";
    if (exists(enc)) fast = p_SherpaOnnxCreateOfflineRecognizer(&c);
    free(enc);
    free(dec);
    free(joi);
    free(tok);
    if (!fast) {
        set_error("Parakeet didn't load from %s", dir);
        return 0;
    }
    return 1;
}

/* The streaming model, for the words as they are said: NVIDIA's Nemotron Speech Streaming
   (cache-aware FastConformer, RNN-T), from sherpa-onnx's folder for it, whose name gives its
   chunk ("...-560ms-int8-..."). Each turn is fed to it frame by frame and decoded a chunk at a
   time as the chunks fill, so the words so far are there to read at any moment, at no cost. */
static double live_pad_s = 0.86;

int32_t pv_live(const char *dir, int32_t threads) {
    if (!lib) return 0;
    SherpaOnnxOnlineRecognizerConfig c;
    memset(&c, 0, sizeof c);
    char *enc = join(dir, "encoder.int8.onnx"), *dec = join(dir, "decoder.int8.onnx"),
         *joi = join(dir, "joiner.int8.onnx"), *tok = join(dir, "tokens.txt");
    c.feat_config.sample_rate = MIC_RATE;
    c.feat_config.feature_dim = 80;
    c.decoding_method = "greedy_search";
    c.model_config.transducer.encoder = enc;
    c.model_config.transducer.decoder = dec;
    c.model_config.transducer.joiner = joi;
    c.model_config.tokens = tok;
    c.model_config.num_threads = threads;
    c.model_config.provider = "cpu";
    c.enable_endpoint = 0;
    if (exists(enc)) live = p_SherpaOnnxCreateOnlineRecognizer(&c);
    free(enc);
    free(dec);
    free(joi);
    free(tok);
    if (!live) {
        set_error("Nemotron didn't load from %s", dir);
        return 0;
    }
    /* The end of a turn is heard once silence is fed after it: a chunk and 0.3 s more (with
       0.3 s alone, a 560 ms model gave "main mess" for "main messages"). */
    const char *ms = strstr(dir, "ms-");
    if (ms) {
        const char *d = ms;
        while (d > dir && d[-1] >= '0' && d[-1] <= '9') d--;
        int chunk = atoi(d);
        if (chunk > 0) live_pad_s = chunk / 1000.0 + 0.3;
    }
    return 1;
}

/* The careful model, for the whole turn, told the names to expect: Qwen3-ASR, from its folder. */
int32_t pv_careful(const char *dir, int32_t threads) {
    if (!lib) return 0;
    SherpaOnnxOfflineRecognizerConfig c;
    memset(&c, 0, sizeof c);
    char *front = join(dir, "conv_frontend.onnx"), *enc = join(dir, "encoder.int8.onnx"),
         *dec = join(dir, "decoder.int8.onnx"), *tok = join(dir, "tokenizer");
    c.decoding_method = "greedy_search";
    c.model_config.qwen3_asr.conv_frontend = front;
    c.model_config.qwen3_asr.encoder = enc;
    c.model_config.qwen3_asr.decoder = dec;
    c.model_config.qwen3_asr.tokenizer = tok;
    c.model_config.qwen3_asr.max_total_len = 512;
    c.model_config.qwen3_asr.max_new_tokens = 128;
    c.model_config.qwen3_asr.temperature = 1e-6f;
    c.model_config.qwen3_asr.top_p = 0.8f;
    c.model_config.qwen3_asr.seed = 42;
    c.model_config.qwen3_asr.hotwords = "";
    c.model_config.num_threads = threads;
    c.model_config.provider = "cpu";
    if (exists(enc)) careful = p_SherpaOnnxCreateOfflineRecognizer(&c);
    free(front);
    free(enc);
    free(dec);
    free(tok);
    if (!careful) {
        set_error("Qwen3-ASR didn't load from %s", dir);
        return 0;
    }
    careful_takes_words = 1;
    return 1;
}

/* Kokoro, from its folder (sherpa-onnx's kokoro-multi-lang-v1_0, or the int8 one); the number of
 * voices. */
int32_t pv_tts(const char *dir, const char *lexicon_name, int32_t threads) {
    if (!lib) return 0;
    SherpaOnnxOfflineTtsConfig c;
    memset(&c, 0, sizeof c);
    char *model = join(dir, "model.onnx"), *voices = join(dir, "voices.bin"),
         *tokens = join(dir, "tokens.txt"), *data = join(dir, "espeak-ng-data"),
         *lexicon = join(dir, lexicon_name), *dict = join(dir, "dict");
    if (!exists(model)) {
        free(model);
        model = join(dir, "model.int8.onnx");
    }
    c.model.kokoro.model = model;
    c.model.kokoro.voices = voices;
    c.model.kokoro.tokens = tokens;
    c.model.kokoro.data_dir = data;
    c.model.kokoro.lexicon = lexicon;
    c.model.kokoro.dict_dir = dict;
    c.model.kokoro.length_scale = 1.0f;
    c.model.num_threads = threads;
    c.model.provider = "cpu";
    c.max_num_sentences = 1;
    if (exists(model)) tts = p_SherpaOnnxCreateOfflineTts(&c);
    free(model);
    free(voices);
    free(tokens);
    free(data);
    free(lexicon);
    free(dict);
    if (!tts) {
        set_error("Kokoro didn't load from %s", dir);
        return 0;
    }
    tts_rate = p_SherpaOnnxOfflineTtsSampleRate(tts);
    return p_SherpaOnnxOfflineTtsNumSpeakers(tts);
}

/* CAM++, the model that tells voices apart; the length of its embeddings. */
int32_t pv_speaker(const char *model, int32_t threads) {
    if (!lib) return 0;
    if (!exists(model)) {
        set_error("there is no %s", model);
        return 0;
    }
    SherpaOnnxSpeakerEmbeddingExtractorConfig c;
    memset(&c, 0, sizeof c);
    c.model = model;
    c.num_threads = threads;
    c.provider = "cpu";
    speaker = p_SherpaOnnxCreateSpeakerEmbeddingExtractor(&c);
    if (!speaker) {
        set_error("the voice model didn't load from %s", model);
        return 0;
    }
    return p_SherpaOnnxSpeakerEmbeddingExtractorDim(speaker);
}

/* ---- The microphone: a ring of samples, written by the device, read a frame at a time */

static pthread_mutex_t mic_lock = PTHREAD_MUTEX_INITIALIZER;
static float *ring;
static int64_t ring_in, ring_out; /* samples written and read, ever */
static int mic_on;

static void mic_put(const float *s, int64_t n) {
    pthread_mutex_lock(&mic_lock);
    if (!ring) ring = calloc(RING, sizeof(float));
    for (int64_t i = 0; i < n; i++) ring[(ring_in + i) % RING] = s[i];
    ring_in += n;
    /* Fallen behind by more than the ring: the oldest is lost. */
    if (ring_in - ring_out > RING) ring_out = ring_in - RING;
    pthread_mutex_unlock(&mic_lock);
}

/* The frame being looked at, the frames before it (for the start of a turn), and the turn. */
/* A recording mixed into what the microphone hears, as it is heard, in real time: a voice in
   the room as it is after echo cancelling, for checking how Pilot is spoken over
   (`--barge-check`) while the speakers and the microphone run for real. */
static pthread_mutex_t mix_lock = PTHREAD_MUTEX_INITIALIZER;
static float *mix;
static int64_t mix_n, mix_at;

static void mix_in(float *s, int64_t n) {
    pthread_mutex_lock(&mix_lock);
    for (int64_t i = 0; i < n && mix_at < mix_n; i++) s[i] += mix[mix_at++];
    pthread_mutex_unlock(&mix_lock);
}

static void start_inject_watch(void);
int64_t pv_mix_wav(const char *path);

static float frame[FRAME];
static float history[PREROLL][FRAME];
static int64_t frames_seen;
static float *turn;
static int64_t turn_len, turn_cap;

static double level(const float *s, int n) {
    double sum = 0;
    for (int i = 0; i < n; i++) sum += (double)s[i] * s[i];
    return n ? sqrt(sum / n) : 0.0;
}

/* Takes the next frame from the microphone and gives it to Silero. Returns 0 when no frame is
   waiting; else 1, plus 2 when it is speech, plus 4 when it is surely speech (for talking over
   Pilot). `rms` gets its level. */
int32_t pv_frame(double *rms) {
    pthread_mutex_lock(&mic_lock);
    if (!ring || ring_in - ring_out < FRAME) {
        pthread_mutex_unlock(&mic_lock);
        return 0;
    }
    for (int i = 0; i < FRAME; i++) frame[i] = ring[(ring_out + i) % RING];
    ring_out += FRAME;
    pthread_mutex_unlock(&mic_lock);
    memcpy(history[frames_seen % PREROLL], frame, sizeof frame);
    frames_seen++;
    *rms = level(frame, FRAME);
    int32_t out = 1;
    if (vad_turn) {
        p_SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad_turn, frame, FRAME);
        if (p_SherpaOnnxVoiceActivityDetectorDetected(vad_turn)) out |= 2;
        p_SherpaOnnxVoiceActivityDetectorClear(vad_turn);
    }
    if (vad_barge) {
        p_SherpaOnnxVoiceActivityDetectorAcceptWaveform(vad_barge, frame, FRAME);
        if (p_SherpaOnnxVoiceActivityDetectorDetected(vad_barge)) out |= 4;
        p_SherpaOnnxVoiceActivityDetectorClear(vad_barge);
    }
    return out;
}

static void turn_add(const float *s, int64_t n) {
    if (turn_len + n > turn_cap) {
        turn_cap = (turn_len + n) * 2 + MIC_RATE;
        turn = realloc(turn, (size_t)turn_cap * sizeof(float));
    }
    memcpy(turn + turn_len, s, (size_t)n * sizeof(float));
    turn_len += n;
}

/* The turn, as the streaming model hears it: fed as the turn grows, and decoded as its chunks
   fill. `live_done` once the end has been asked for (silence fed, input finished); were the turn
   to go on after that, it is heard again from its start. */
static const SherpaOnnxOnlineStream *live_stream;
static int64_t live_fed;
static int live_done;
/* The careful model was asked since the turn last grew: a fast transcript asked for now is a
   stand-in for the careful one, so it is the whole turn's, with its end heard. */
static int careful_asked;

static void live_decode(void) {
    while (p_SherpaOnnxIsOnlineStreamReady(live, live_stream)) {
        p_SherpaOnnxDecodeOnlineStream(live, live_stream);
    }
}

static void live_catch_up(void) {
    if (!live) return;
    if (!live_stream || live_done) {
        if (live_stream) p_SherpaOnnxDestroyOnlineStream(live_stream);
        live_stream = p_SherpaOnnxCreateOnlineStream(live);
        live_fed = 0;
        live_done = 0;
        if (!live_stream) return;
    }
    if (turn_len > live_fed) {
        p_SherpaOnnxOnlineStreamAcceptWaveform(live_stream, MIC_RATE, turn + live_fed,
                                               (int32_t)(turn_len - live_fed));
        live_fed = turn_len;
        live_decode();
    }
}

/* The words so far, or, with `end`, the whole turn's (silence fed after it to hear its end). */
static int64_t live_text(int end, char *out, int64_t cap) {
    live_catch_up();
    if (!live_stream) {
        set_error("%sNemotron couldn't start a stream", "");
        return -1;
    }
    if (end && !live_done) {
        int32_t n = (int32_t)(live_pad_s * MIC_RATE);
        float *pad = calloc((size_t)n, sizeof(float));
        p_SherpaOnnxOnlineStreamAcceptWaveform(live_stream, MIC_RATE, pad, n);
        free(pad);
        p_SherpaOnnxOnlineStreamInputFinished(live_stream);
        live_decode();
        live_done = 1;
    }
    const SherpaOnnxOnlineRecognizerResult *res = p_SherpaOnnxGetOnlineStreamResult(live, live_stream);
    int64_t n = 0;
    if (res && res->text) {
        n = (int64_t)strlen(res->text);
        if (n > cap) n = cap;
        memcpy(out, res->text, (size_t)n);
    }
    if (res) p_SherpaOnnxDestroyOnlineRecognizerResult(res);
    return n;
}

/* Starts a turn with the frames before this one (`preroll` of them, at most 16) and this one. */
void pv_turn_start(int32_t preroll) {
    turn_len = 0;
    if (preroll > PREROLL) preroll = PREROLL;
    int64_t have = frames_seen - 1;
    if (preroll > have) preroll = (int32_t)have;
    for (int64_t i = frames_seen - 1 - preroll; i < frames_seen - 1; i++) {
        if (i >= 0) turn_add(history[i % PREROLL], FRAME);
    }
    turn_add(frame, FRAME);
    careful_asked = 0;
    if (live) {
        if (live_stream) p_SherpaOnnxDestroyOnlineStream(live_stream);
        live_stream = NULL;
        live_catch_up();
    }
}

/* Adds this frame to the turn. */
void pv_turn_add(void) {
    turn_add(frame, FRAME);
    careful_asked = 0;
    /* After the end was asked for, the turn is heard again only if its words are asked for. */
    if (!live_done) live_catch_up();
}

int64_t pv_turn_samples(void) {
    return turn_len;
}

/* Saves the turn as a WAV, to hear what was heard. */
int32_t pv_turn_save(const char *path) {
    FILE *f = fopen(path, "wb");
    if (!f) return 0;
    int32_t bytes = (int32_t)(turn_len * 2);
    int32_t rate = MIC_RATE, byte_rate = MIC_RATE * 2, sub = 16, fmt = 1 | (1 << 16);
    int32_t chunk = 36 + bytes, align = 2 | (16 << 16);
    fwrite("RIFF", 1, 4, f);
    fwrite(&chunk, 4, 1, f);
    fwrite("WAVEfmt ", 1, 8, f);
    fwrite(&sub, 4, 1, f);
    fwrite(&fmt, 4, 1, f);
    fwrite(&rate, 4, 1, f);
    fwrite(&byte_rate, 4, 1, f);
    fwrite(&align, 4, 1, f);
    fwrite("data", 1, 4, f);
    fwrite(&bytes, 4, 1, f);
    for (int64_t i = 0; i < turn_len; i++) {
        float v = turn[i] < -1 ? -1 : turn[i] > 1 ? 1 : turn[i];
        int16_t s = (int16_t)(v * 32767);
        fwrite(&s, 2, 1, f);
    }
    fclose(f);
    return 1;
}

/* The language the careful model writes, as Qwen3-ASR names it ("English"); empty to let it
   guess. */
static char careful_language[64] = "English";

void pv_language(const char *name) {
    snprintf(careful_language, sizeof careful_language, "%s", name ? name : "");
}

/* What was said in the turn, into `out` (UTF-8); its length, or -1 when the model failed.
   `which` is 0 for the fast model, 1 for the careful one, which is given `words`, the names to
   expect, joined with commas. */
int64_t pv_transcribe(int32_t which, const char *words, char *out, int64_t cap) {
    if (live && !(which == 1 && careful)) {
        /* Nemotron: the words so far while the user speaks; the whole turn when it stands in
           for the careful model (not loaded, or asked just before and failed). */
        if (turn_len < MIC_RATE / 5) return 0;
        int end = which == 1 || careful_asked;
        return live_text(end, out, cap);
    }
    if (which == 1) careful_asked = 1;
    const SherpaOnnxOfflineRecognizer *r = which == 1 && careful ? careful : fast;
    if (!r) r = careful;
    if (!r) {
        set_error("%sno speech model is loaded", "");
        return -1;
    }
    if (turn_len < MIC_RATE / 5) return 0;
    const SherpaOnnxOfflineStream *s = p_SherpaOnnxCreateOfflineStream(r);
    if (!s) return -1;
    if (r == careful && careful_takes_words && words && words[0]) {
        p_SherpaOnnxOfflineStreamSetOption(s, "hotwords", words);
    }
    /* Held to one language, Qwen3-ASR doesn't write a short English word in Chinese
       ("hey" as 嘿), which it does about one time in five when left to guess. */
    if (r == careful && careful_language[0]) {
        p_SherpaOnnxOfflineStreamSetOption(s, "language", careful_language);
    }
    p_SherpaOnnxAcceptWaveformOffline(s, MIC_RATE, turn, (int32_t)turn_len);
    p_SherpaOnnxDecodeOfflineStream(r, s);
    const SherpaOnnxOfflineRecognizerResult *res = p_SherpaOnnxGetOfflineStreamResult(s);
    int64_t n = 0;
    if (res && res->text) {
        n = (int64_t)strlen(res->text);
        if (n > cap) n = cap;
        memcpy(out, res->text, (size_t)n);
    }
    if (res) p_SherpaOnnxDestroyOfflineRecognizerResult(res);
    p_SherpaOnnxDestroyOfflineStream(s);
    return n;
}

/* The turn's voice as an embedding, into `out`; its length, or 0 when the turn is too short or
   the model isn't loaded. */
int32_t pv_embed(double *out, int32_t cap) {
    if (!speaker || turn_len < MIC_RATE / 2) return 0;
    const SherpaOnnxOnlineStream *s = p_SherpaOnnxSpeakerEmbeddingExtractorCreateStream(speaker);
    if (!s) return 0;
    p_SherpaOnnxOnlineStreamAcceptWaveform(s, MIC_RATE, turn, (int32_t)turn_len);
    p_SherpaOnnxOnlineStreamInputFinished(s);
    int32_t n = 0;
    if (p_SherpaOnnxSpeakerEmbeddingExtractorIsReady(speaker, s)) {
        const float *e = p_SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding(speaker, s);
        if (e) {
            n = p_SherpaOnnxSpeakerEmbeddingExtractorDim(speaker);
            if (n > cap) n = cap;
            for (int32_t i = 0; i < n; i++) out[i] = e[i];
            p_SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding(e);
        }
    }
    p_SherpaOnnxDestroyOnlineStream(s);
    return n;
}

/* ---- The speaker: chunks of sound, played in order */

typedef struct Chunk {
    int64_t id;
    float *samples;
    int64_t n, at;
    int first, last;
    struct Chunk *next;
} Chunk;

static pthread_mutex_t out_lock = PTHREAD_MUTEX_INITIALIZER;
static Chunk *head, *tail;
static double playing_since = -1;
/* What has happened to the chunks, for the engine: 1 sound, 2 said, with the say's number. */
#define EVENTS 256
static int32_t ev_kind[EVENTS];
static int64_t ev_id[EVENTS];
static int64_t ev_in, ev_out;

static void event(int32_t kind, int64_t id) {
    if (id < 0) return;
    if (ev_in - ev_out >= EVENTS) ev_out++;
    ev_kind[ev_in % EVENTS] = kind;
    ev_id[ev_in % EVENTS] = id;
    ev_in++;
}

/* How loud Pilot plays its voice: 1, or lower while someone may be starting to speak over it
   (`pv_duck`), reached smoothly so the change makes no click. */
static float gain_now = 1.0f, gain_want = 1.0f;

/* Lowers Pilot's voice at once (`on`), for speech over it that may be the user's, until it is
   known to be (a hush) or not (back up). */
void pv_duck(int32_t on) {
    pthread_mutex_lock(&out_lock);
    gain_want = on ? 0.25f : 1.0f;
    pthread_mutex_unlock(&out_lock);
}

/* Fills `out` with the next `n` samples of the queue, and silence after; called by the device. */
static void fill(float *out, int64_t n) {
    int64_t filled = 0;
    pthread_mutex_lock(&out_lock);
    while (filled < n && head) {
        Chunk *c = head;
        if (c->first) {
            event(1, c->id);
            c->first = 0;
        }
        /* Any chunk of a say sounding is Pilot speaking, not only its first: the queue can run
           dry between two sentences, and the next must count as speaking again. */
        if (playing_since < 0 && c->id >= 0) playing_since = now_ms();
        int64_t take = c->n - c->at;
        if (take > n - filled) take = n - filled;
        memcpy(out + filled, c->samples + c->at, (size_t)take * sizeof(float));
        filled += take;
        c->at += take;
        if (c->at >= c->n) {
            head = c->next;
            if (!head) tail = NULL;
            if (c->last) event(2, c->id);
            free(c->samples);
            free(c);
        }
    }
    if (!head) playing_since = -1;
    /* About 10 ms to go from one gain to the other. */
    const float step = 100.0f / (float)tts_rate;
    for (int64_t i = 0; i < filled; i++) {
        if (gain_now < gain_want) gain_now = fminf(gain_want, gain_now + step);
        else if (gain_now > gain_want) gain_now = fmaxf(gain_want, gain_now - step);
        out[i] *= gain_now;
    }
    pthread_mutex_unlock(&out_lock);
    for (int64_t i = filled; i < n; i++) out[i] = 0;
}

static void queue_samples(int64_t id, const float *s, int64_t n, int first, int last) {
    Chunk *c = calloc(1, sizeof *c);
    c->id = id;
    c->n = n > 0 ? n : 1;
    c->samples = calloc((size_t)c->n, sizeof(float));
    if (n > 0) memcpy(c->samples, s, (size_t)n * sizeof(float));
    c->first = first;
    c->last = last;
    pthread_mutex_lock(&out_lock);
    if (tail) tail->next = c;
    else head = c;
    tail = c;
    pthread_mutex_unlock(&out_lock);
}

/* Says `text` with Kokoro in voice `voice` at `speed`, and queues it, as part of say `id`
   (`first` and `last` say whether it starts or ends it). The milliseconds it took to make, or
   -1 when Kokoro failed (an empty chunk is queued then, so the say still ends). */
/* Sentences are made into sound on a thread of their own, in order, so that the engine goes
   on hearing the microphone while Kokoro works (a sentence takes it a second or two on a CPU),
   and the next sentence is made while this one plays. A hush drops those not yet made, and one
   being made when it came is dropped once it is. */
typedef struct Say {
    char *text;
    int32_t voice;
    double speed;
    int64_t id;
    int first, last;
    long round;
    struct Say *next;
} Say;

static pthread_mutex_t say_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t say_ready = PTHREAD_COND_INITIALIZER;
static Say *say_head, *say_tail;
static long say_round; /* raised by each hush */
static int say_making;  /* a sentence is being made now */
static int say_thread_on;

static void *say_worker(void *unused) {
    (void)unused;
    for (;;) {
        pthread_mutex_lock(&say_lock);
        while (!say_head) pthread_cond_wait(&say_ready, &say_lock);
        Say *s = say_head;
        say_head = s->next;
        if (!say_head) say_tail = NULL;
        int wanted = s->round == say_round;
        say_making = wanted;
        pthread_mutex_unlock(&say_lock);
        if (wanted) {
            const SherpaOnnxGeneratedAudio *a = NULL;
            if (tts && s->text[0]) a = p_SherpaOnnxOfflineTtsGenerate(tts, s->text, s->voice, (float)s->speed);
            pthread_mutex_lock(&say_lock);
            /* Queued under say_lock, so a hush can't come between the check and the queueing. */
            if (s->round == say_round) {
                if (a) queue_samples(s->id, a->samples, a->n, s->first, s->last);
                else queue_samples(s->id, NULL, 0, s->first, s->last);
            }
            say_making = 0;
            pthread_mutex_unlock(&say_lock);
            if (a) p_SherpaOnnxDestroyOfflineTtsGeneratedAudio(a);
        }
        free(s->text);
        free(s);
    }
    return NULL;
}

/* Drops the sentences still to be made and waits, up to three seconds, for the one being made:
   before the program ends, so that nothing is in a model then. */
void pv_shutdown(void) {
    pthread_mutex_lock(&say_lock);
    say_round++;
    while (say_head) {
        Say *s = say_head;
        say_head = s->next;
        free(s->text);
        free(s);
    }
    say_tail = NULL;
    pthread_mutex_unlock(&say_lock);
    for (int i = 0; i < 300; i++) {
        pthread_mutex_lock(&say_lock);
        int busy = say_making;
        pthread_mutex_unlock(&say_lock);
        if (!busy) break;
        usleep(10000);
    }
}

/* Says `text` with Kokoro in voice `voice` at `speed`, as part of say `id` (`first` and `last`
   say whether it starts or ends it): queued to be made into sound and played, at once. 0, or
   -1 when Kokoro isn't loaded. */
double pv_say(const char *text, int32_t voice, double speed, int64_t id, int32_t first, int32_t last) {
    if (!tts) {
        queue_samples(id, NULL, 0, first, last);
        set_error("%sKokoro isn't loaded", "");
        return -1;
    }
    Say *s = calloc(1, sizeof *s);
    s->text = strdup(text ? text : "");
    s->voice = voice;
    s->speed = speed;
    s->id = id;
    s->first = first;
    s->last = last;
    pthread_mutex_lock(&say_lock);
    if (!say_thread_on) {
        pthread_t t;
        say_thread_on = pthread_create(&t, NULL, say_worker, NULL) == 0;
        if (say_thread_on) pthread_detach(t);
    }
    s->round = say_round;
    if (say_tail) say_tail->next = s;
    else say_head = s;
    say_tail = s;
    pthread_cond_signal(&say_ready);
    pthread_mutex_unlock(&say_lock);
    return 0;
}

/* A soft, short tick, so the user knows a turn was heard: 50 ms of a falling tone. */
void pv_tick(void) {
    int n = tts_rate / 20;
    float *s = malloc(sizeof(float) * (size_t)n);
    for (int i = 0; i < n; i++) {
        double t = (double)i / tts_rate;
        s[i] = (float)(0.12 * sin(2 * M_PI * (880 - 2400 * t) * t) * exp(-t * 60));
    }
    queue_samples(-1, s, n, 0, 0);
    free(s);
}

/* Stops at once and forgets what is queued; the numbers of the says that were dropped go in
   `ids`, and how many is returned. */
int32_t pv_hush(int64_t *ids, int32_t cap) {
    int32_t n = 0;
    /* Sentences not made yet, and the one being made, are dropped too. */
    pthread_mutex_lock(&say_lock);
    say_round++;
    for (Say *s = say_head; s; s = s->next) {
        int seen = 0;
        for (int32_t i = 0; i < n; i++) seen |= ids[i] == s->id;
        if (!seen && s->id >= 0 && n < cap) ids[n++] = s->id;
    }
    pthread_mutex_unlock(&say_lock);
    pthread_mutex_lock(&out_lock);
    Chunk *c = head;
    while (c) {
        Chunk *next = c->next;
        int seen = 0;
        for (int32_t i = 0; i < n; i++) seen |= ids[i] == c->id;
        if (!seen && c->id >= 0 && n < cap) ids[n++] = c->id;
        free(c->samples);
        free(c);
        c = next;
    }
    head = tail = NULL;
    playing_since = -1;
    gain_now = gain_want = 1.0f;
    pthread_mutex_unlock(&out_lock);
    return n;
}

/* How long the speaker has been playing without a break, in milliseconds; -1 when silent. */
double pv_speaking_ms(void) {
    pthread_mutex_lock(&out_lock);
    double since = playing_since;
    pthread_mutex_unlock(&out_lock);
    return since < 0 ? -1 : now_ms() - since;
}

/* Whether anything is queued to play. */
int32_t pv_busy(void) {
    pthread_mutex_lock(&say_lock);
    int32_t b = say_head != NULL || say_making;
    pthread_mutex_unlock(&say_lock);
    pthread_mutex_lock(&out_lock);
    b = b || head != NULL;
    pthread_mutex_unlock(&out_lock);
    return b;
}

/* The next thing that happened to the queue: 0 none, 1 a say started to sound, 2 a say was
   played to the end; its number in `id`. */
int32_t pv_event(int64_t *id) {
    pthread_mutex_lock(&out_lock);
    int32_t k = 0;
    if (ev_out < ev_in) {
        k = ev_kind[ev_out % EVENTS];
        *id = ev_id[ev_out % EVENTS];
        ev_out++;
    }
    pthread_mutex_unlock(&out_lock);
    return k;
}

/* ---- The devices */

#ifdef __APPLE__

static AudioQueueRef in_q, out_q;

static void heard(void *user, AudioQueueRef q, AudioQueueBufferRef b, const AudioTimeStamp *t,
                  UInt32 packets, const AudioStreamPacketDescription *d) {
    (void)user;
    (void)t;
    (void)packets;
    (void)d;
    mix_in((float *)b->mAudioData, b->mAudioDataByteSize / sizeof(float));
    mic_put((const float *)b->mAudioData, b->mAudioDataByteSize / sizeof(float));
    if (mic_on) AudioQueueEnqueueBuffer(q, b, 0, NULL);
}

static void play(void *user, AudioQueueRef q, AudioQueueBufferRef b) {
    (void)user;
    int64_t n = b->mAudioDataBytesCapacity / sizeof(float);
    fill((float *)b->mAudioData, n);
    b->mAudioDataByteSize = (UInt32)(n * sizeof(float));
    AudioQueueEnqueueBuffer(q, b, 0, NULL);
}

static AudioStreamBasicDescription mono(double rate) {
    AudioStreamBasicDescription f;
    memset(&f, 0, sizeof f);
    f.mSampleRate = rate;
    f.mFormatID = kAudioFormatLinearPCM;
    f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    f.mBytesPerPacket = 4;
    f.mFramesPerPacket = 1;
    f.mBytesPerFrame = 4;
    f.mChannelsPerFrame = 1;
    f.mBitsPerChannel = 32;
    return f;
}

/* Voice Processing I/O, while the microphone is open: the microphone and the speaker in one
   unit, so that what Pilot says is taken back out of what the microphone hears (Apple's echo
   canceller, with its noise suppression), and the user can be heard over it. Other apps' sound
   isn't taken out by it; their ducking is kept at its least, so music doesn't drop when Pilot
   listens. PILOT_NO_VPIO=1 in the environment uses the plain microphone. */
static void vp_say(const char *what, OSStatus s) {
    const char *on = getenv("PILOT_VPIO_DEBUG");
    if (on && on[0] == '1') fprintf(stderr, "%.0f vpio: %s (%d)\n", fmod(now_ms(), 100000.0), what, (int)s);
}

static AudioUnit vp;
static int vp_running;
/* The unit runs both sides at Kokoro's rate (it takes only one); the microphone is brought down
   to MIC_RATE as it comes, by linear interpolation: where the next sample falls between two of
   the unit's, and the last of the unit's before it. */
static double vp_pos;
static float vp_last;

static OSStatus vp_heard(void *user, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *t,
                         UInt32 bus, UInt32 n, AudioBufferList *unused) {
    (void)user;
    (void)bus;
    (void)unused;
    float s[4096];
    if (n > 4096) n = 4096;
    AudioBufferList l;
    l.mNumberBuffers = 1;
    l.mBuffers[0].mNumberChannels = 1;
    l.mBuffers[0].mDataByteSize = n * sizeof(float);
    l.mBuffers[0].mData = s;
    if (AudioUnitRender(vp, flags, t, 1, n, &l) != 0 || !mic_on) return 0;
    float down[4096];
    int64_t k = 0;
    const double step = (double)tts_rate / MIC_RATE;
    /* vp_pos counts from the sample before this buffer (vp_last), at index -1. */
    while (vp_pos < n - 1 && k < 4096) {
        int64_t i = (int64_t)floor(vp_pos);
        double f = vp_pos - i;
        float a = i < 0 ? vp_last : s[i], b = s[i + 1];
        down[k++] = (float)(a + (b - a) * f);
        vp_pos += step;
    }
    vp_pos -= n;
    vp_last = s[n - 1];
    mix_in(down, k);
    mic_put(down, k);
    return 0;
}

static OSStatus vp_play(void *user, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *t,
                        UInt32 bus, UInt32 n, AudioBufferList *out) {
    (void)user;
    (void)flags;
    (void)t;
    (void)bus;
    fill((float *)out->mBuffers[0].mData, n);
    return 0;
}

static AudioStreamBasicDescription mono(double rate);

static int vp_open(void) {
    const char *off = getenv("PILOT_NO_VPIO");
    if (off && off[0] == '1') return 0;
    vp_say("opening", 0);
    AudioComponentDescription d = {kAudioUnitType_Output, kAudioUnitSubType_VoiceProcessingIO,
                                   kAudioUnitManufacturer_Apple, 0, 0};
    AudioComponent c = AudioComponentFindNext(NULL, &d);
    if (!c || AudioComponentInstanceNew(c, &vp) != 0) return 0;
    UInt32 one = 1;
    AudioStreamBasicDescription in = mono(tts_rate), out = mono(tts_rate);
    vp_pos = -1;
    vp_last = 0;
    AURenderCallbackStruct heard_cb = {vp_heard, NULL}, play_cb = {vp_play, NULL};
    int ok = AudioUnitSetProperty(vp, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, &one,
                                  sizeof one) == 0 &&
             AudioUnitSetProperty(vp, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1, &in,
                                  sizeof in) == 0 &&
             AudioUnitSetProperty(vp, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &out,
                                  sizeof out) == 0 &&
             AudioUnitSetProperty(vp, kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, 1,
                                  &heard_cb, sizeof heard_cb) == 0 &&
             AudioUnitSetProperty(vp, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &play_cb,
                                  sizeof play_cb) == 0;
    vp_say(ok ? "set up" : "setting up failed", 0);
    if (ok) {
        if (__builtin_available(macOS 14.0, *)) {
            AUVoiceIOOtherAudioDuckingConfiguration duck = {true, kAUVoiceIOOtherAudioDuckingLevelMin};
            AudioUnitSetProperty(vp, kAUVoiceIOProperty_OtherAudioDuckingConfiguration, kAudioUnitScope_Global, 0,
                                 &duck, sizeof duck);
        }
        OSStatus st = AudioUnitInitialize(vp);
        vp_say("initialized", st);
        ok = st == 0;
    }
    mic_on = ok;
    OSStatus started = ok ? AudioOutputUnitStart(vp) : -1;
    vp_say("started", started);
    if (ok && started != 0) {
        AudioUnitUninitialize(vp);
        ok = 0;
    }
    if (!ok) {
        mic_on = 0;
        AudioComponentInstanceDispose(vp);
        vp = NULL;
        return 0;
    }
    vp_running = 1;
    /* What Pilot says goes through the unit now, for it to know what to take out. */
    if (out_q) AudioQueuePause(out_q);
    return 1;
}

static void vp_close(void) {
    mic_on = 0;
    AudioOutputUnitStop(vp);
    AudioUnitUninitialize(vp);
    AudioComponentInstanceDispose(vp);
    vp = NULL;
    vp_running = 0;
    if (out_q) AudioQueueStart(out_q, NULL);
}

/* The user taking over while Pilot works, as Skydive stops: moving or clicking the mouse, or
   pressing Esc twice. A thread looks every 30 ms at the system's input state, which needs no
   permission beyond what Pilot has; Pilot's own clicks and keys (`pv_own_input`) don't count. */
static double own_input_at = -1e12;
static volatile int32_t took_over;
static volatile int32_t hushed_for_user;
static int watching_user;
int32_t pv_hush(int64_t *ids, int32_t cap);

/* The user took over (`kind`): noted for the command, and Pilot's voice, if it is speaking,
   stops at once, whatever the rest of Pilot is busy with. */
static void user_took_over(int32_t kind) {
    took_over = kind;
    if (pv_speaking_ms() >= 0 || pv_busy()) {
        int64_t ids[64];
        pv_hush(ids, 64);
        hushed_for_user = 1;
    }
}

static double since_ms(CGEventType t) {
    return CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, t) * 1000.0;
}

static void *watch_user(void *unused) {
    (void)unused;
    double esc_last = -1e12;
    int esc_was_down = 0;
    for (;;) {
        double now = now_ms();
        double idle = since_ms(kCGEventMouseMoved);
        double d = since_ms(kCGEventLeftMouseDragged);
        if (d < idle) idle = d;
        d = since_ms(kCGEventLeftMouseDown);
        if (d < idle) idle = d;
        d = since_ms(kCGEventRightMouseDown);
        if (d < idle) idle = d;
        if (idle < 100 && now - idle > own_input_at + 500 && took_over != 1) user_took_over(1);
        int down = CGEventSourceKeyState(kCGEventSourceStateHIDSystemState, (CGKeyCode)53);
        if (down && !esc_was_down && now > own_input_at + 500) {
            if (now - esc_last < 700) {
                user_took_over(2);
                esc_last = -1e12;
            } else {
                esc_last = now;
            }
        }
        esc_was_down = down;
        usleep(30000);
    }
    return NULL;
}

/* Starts watching for the user taking over, once. */
void pv_watch_user(void) {
    if (watching_user) return;
    watching_user = 1;
    pthread_t t;
    if (pthread_create(&t, NULL, watch_user, NULL) == 0) pthread_detach(t);
}

/* Pilot is about to click, type or press keys itself: what follows isn't the user. */
void pv_own_input(void) {
    own_input_at = now_ms();
}

/* Whether Pilot's voice was stopped for the user taking over since this was last asked. */
int32_t pv_hushed_for_user(void) {
    int32_t h = hushed_for_user;
    hushed_for_user = 0;
    return h;
}

/* Whether the user took over since this was last asked: 0 no, 1 the mouse, 2 Esc twice. */
int32_t pv_took_over(void) {
    int32_t k = took_over;
    took_over = 0;
    return k;
}

/* Whether the microphone is heard through Voice Processing I/O. */
int32_t pv_echo_cancelled(void) {
    return vp_running;
}

/* Opens the microphone (macOS asks the user the first time); 1 when it is open. */
int32_t pv_mic_open(void) {
    start_inject_watch();
    if (in_q || vp_running) return 1;
    if (vp_open()) return 1;
    AudioStreamBasicDescription f = mono(MIC_RATE);
    OSStatus s = AudioQueueNewInput(&f, heard, NULL, NULL, NULL, 0, &in_q);
    if (s != 0) {
        in_q = NULL;
        set_error("the microphone didn't open (%s)", "AudioQueueNewInput");
        return 0;
    }
    mic_on = 1;
    for (int i = 0; i < 4; i++) {
        AudioQueueBufferRef b;
        AudioQueueAllocateBuffer(in_q, FRAME * sizeof(float), &b);
        AudioQueueEnqueueBuffer(in_q, b, 0, NULL);
    }
    if (AudioQueueStart(in_q, NULL) != 0) {
        AudioQueueDispose(in_q, true);
        in_q = NULL;
        mic_on = 0;
        set_error("the microphone didn't start (%s)", "is Pilot allowed to use it?");
        return 0;
    }
    return 1;
}

/* Closes the microphone, so macOS shows it off, and forgets what it heard. */
void pv_mic_close(void) {
    if (vp_running) vp_close();
    if (in_q) {
        mic_on = 0;
        AudioQueueStop(in_q, true);
        AudioQueueDispose(in_q, true);
        in_q = NULL;
    }
    pthread_mutex_lock(&mic_lock);
    ring_out = ring_in;
    pthread_mutex_unlock(&mic_lock);
}

/* Opens the speaker, at Kokoro's rate, and keeps it open: 20 ms buffers, so a hush is heard at
   once. */
int32_t pv_out_open(void) {
    if (out_q) return 1;
    AudioStreamBasicDescription f = mono(tts_rate);
    if (AudioQueueNewOutput(&f, play, NULL, NULL, NULL, 0, &out_q) != 0) {
        out_q = NULL;
        set_error("the speaker didn't open (%s)", "AudioQueueNewOutput");
        return 0;
    }
    for (int i = 0; i < 3; i++) {
        AudioQueueBufferRef b;
        AudioQueueAllocateBuffer(out_q, (UInt32)(tts_rate / 50 * sizeof(float)), &b);
        play(NULL, out_q, b);
    }
    AudioQueueStart(out_q, NULL);
    return 1;
}

static UInt32 get_size(AudioObjectID obj, UInt32 selector) {
    AudioObjectPropertyAddress a = {selector, kAudioObjectPropertyScopeGlobal, 0};
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(obj, &a, 0, NULL, &size) != 0) return 0;
    return size;
}

static int get(AudioObjectID obj, UInt32 selector, void *out, UInt32 size) {
    AudioObjectPropertyAddress a = {selector, kAudioObjectPropertyScopeGlobal, 0};
    return AudioObjectGetPropertyData(obj, &a, 0, NULL, &size, out) == 0;
}

#define FOURCC(a, b, c, d) (((UInt32)(a) << 24) | ((UInt32)(b) << 16) | ((UInt32)(c) << 8) | (UInt32)(d))

/* The other processes playing sound now, by name, one a line, into `out` (macOS 14.2 and
   later, through Core Audio's process objects); the length, or -1 where it can't be read. */
int64_t pv_playing(char *out, int64_t cap) {
    UInt32 size = get_size(kAudioObjectSystemObject, FOURCC('p', 'r', 's', '#'));
    if (size == 0) return -1;
    AudioObjectID *objs = malloc(size);
    if (!get(kAudioObjectSystemObject, FOURCC('p', 'r', 's', '#'), objs, size)) {
        free(objs);
        return -1;
    }
    int64_t n = 0;
    pid_t me = getpid();
    for (UInt32 i = 0; i < size / sizeof(AudioObjectID); i++) {
        UInt32 running = 0;
        pid_t pid = 0;
        if (!get(objs[i], FOURCC('p', 'i', 'r', 'o'), &running, sizeof running) || !running) continue;
        if (!get(objs[i], FOURCC('p', 'p', 'i', 'd'), &pid, sizeof pid) || pid <= 0 || pid == me) continue;
        char name[256];
        if (proc_name(pid, name, sizeof name) <= 0) continue;
        int64_t len = (int64_t)strlen(name);
        if (n + len + 1 > cap) break;
        memcpy(out + n, name, (size_t)len);
        n += len;
        out[n++] = '\n';
    }
    free(objs);
    return n;
}

#else

/* No device, so no echo cancelling, and no user input to watch. */
int32_t pv_echo_cancelled(void) {
    return 0;
}

void pv_watch_user(void) {}
void pv_own_input(void) {}
int32_t pv_hushed_for_user(void) {
    return 0;
}
int32_t pv_took_over(void) {
    return 0;
}

/* No device: the microphone is what `pv_feed` gives, and a thread plays the speaker's queue to
   nowhere, at real speed times `pace`. */
static int out_open;
static double pace = 1.0;

int32_t pv_mic_open(void) {
    mic_on = 1;
    return 1;
}

void pv_mic_close(void) {
    mic_on = 0;
    pthread_mutex_lock(&mic_lock);
    ring_out = ring_in;
    pthread_mutex_unlock(&mic_lock);
}

static void *nowhere(void *arg) {
    (void)arg;
    float buf[480];
    for (;;) {
        int64_t n = tts_rate / 50;
        if (n > 480) n = 480;
        fill(buf, n);
        usleep((useconds_t)(20000 / pace));
    }
    return NULL;
}

int32_t pv_out_open(void) {
    if (out_open) return 1;
    pthread_t t;
    if (pthread_create(&t, NULL, nowhere, NULL) != 0) return 0;
    pthread_detach(t);
    out_open = 1;
    return 1;
}

int64_t pv_playing(char *out, int64_t cap) {
    (void)out;
    (void)cap;
    return -1;
}

#endif

/* Gives the microphone samples, as if heard: for tests, and on systems with no device. */
void pv_feed(const double *samples, int64_t n) {
    float buf[1024];
    for (int64_t i = 0; i < n; i += 1024) {
        int64_t k = n - i < 1024 ? n - i : 1024;
        for (int64_t j = 0; j < k; j++) buf[j] = (float)samples[i + j];
        mic_put(buf, k);
    }
}

/* Mixes a WAV file (16 kHz) into what the microphone hears from now on, in real time; its length
   in samples, or -1. */
int64_t pv_mix_wav(const char *path) {
    if (!lib) return -1;
    const SherpaOnnxWave *w = p_SherpaOnnxReadWave(path);
    if (!w) return -1;
    pthread_mutex_lock(&mix_lock);
    free(mix);
    mix = malloc(sizeof(float) * (size_t)(w->num_samples > 0 ? w->num_samples : 1));
    memcpy(mix, w->samples, sizeof(float) * (size_t)w->num_samples);
    mix_n = w->num_samples;
    mix_at = 0;
    pthread_mutex_unlock(&mix_lock);
    int64_t n = w->num_samples;
    p_SherpaOnnxFreeWave(w);
    return n;
}

/* For testing a running Pilot end to end: with PILOT_TEST_INJECT=1 in its environment, a WAV
   file put at /tmp/pilot-inject.wav is said into the microphone (`pv_mix_wav`) and removed. */
static void *inject_watch(void *unused) {
    (void)unused;
    for (;;) {
        if (exists("/tmp/pilot-inject.wav")) {
            usleep(50000);
            pv_mix_wav("/tmp/pilot-inject.wav");
            unlink("/tmp/pilot-inject.wav");
        }
        usleep(20000);
    }
    return NULL;
}

static void start_inject_watch(void) {
    static int started;
    const char *on = getenv("PILOT_TEST_INJECT");
    if (started || !on || on[0] != '1') return;
    started = 1;
    pthread_t t;
    if (pthread_create(&t, NULL, inject_watch, NULL) == 0) pthread_detach(t);
}

/* Gives the microphone a WAV file, at 16 kHz; its length in samples, or -1. */
int64_t pv_feed_wav(const char *path) {
    if (!lib) return -1;
    const SherpaOnnxWave *w = p_SherpaOnnxReadWave(path);
    if (!w) return -1;
    int64_t n = w->num_samples;
    if (w->sample_rate == MIC_RATE) {
        mic_put(w->samples, n);
    } else {
        /* Nearest sample is enough for a test. */
        int64_t m = n * MIC_RATE / w->sample_rate;
        float *s = malloc(sizeof(float) * (size_t)m);
        for (int64_t i = 0; i < m; i++) s[i] = w->samples[i * w->sample_rate / MIC_RATE];
        mic_put(s, m);
        free(s);
        n = m;
    }
    p_SherpaOnnxFreeWave(w);
    return n;
}

/* How many cores the models may use: the fast ones, on a Mac with two kinds. */
int64_t pv_cores(void) {
#ifdef __APPLE__
    int n = 0;
    size_t size = sizeof n;
    if (sysctlbyname("hw.perflevel0.logicalcpu", &n, &size, NULL, 0) == 0 && n > 0) return n;
#endif
    long c = sysconf(_SC_NPROCESSORS_ONLN);
    return c > 0 ? c : 2;
}
