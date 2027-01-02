
/* ---------- an Android app (`uni build --app --target android`) ----------

   The program is `lib/<abi>/libmain.so` in the APK, and the app's activity is Android's own
   NativeActivity, which loads it and calls `ANativeActivity_onCreate` on the app's main thread
   (src/apk.rs). That returns at once: the program's `main` runs on a thread of its own, with
   what it prints going to the log (`adb logcat -s TAG`), in the folder that is the app's own,
   and reading its assets from the APK.

   The program ends one way, whatever ends it: `main` returning, a panic, `os.exit`, or running
   out of memory (those three call `exit`, which runs `uni_android_at_exit`). What was printed
   is sent to the log, the activity is finished, and the process ends when Android has
   destroyed it: ending it while the activity is still showing would look to Android like a
   crash, and Android would open the app again.

   Meanwhile the main thread takes the window's input, as Android requires of every app: an
   event left unanswered for five seconds is "App isn't responding". A program with `std ui`
   draws in the window and hears its touches and keys (std/native/ui_android.c, which this calls
   where the program has it); in any other, the main thread paints the window black, so that
   Android shows it, and Back finishes the activity. When the activity is closed the program is then sent SIGTERM, as closing a terminal sends a command-line program a
   signal, so a program that listens for `signal.Terminate` can finish what it is doing. An
   activity that Android makes again without the app closing (a change of configuration the
   manifest does not list) finds the program still running. */
#include <android/asset_manager.h>
#include <android/input.h>
#include <android/log.h>
#include <android/looper.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/system_properties.h>
#include <time.h>
#include <unistd.h>

/* Declared by <unistd.h> only with _GNU_SOURCE. */
extern int pipe2(int fds[2], int flags);

#ifndef UNI_ANDROID_TAG
#define UNI_ANDROID_TAG "uni"
#endif

/* The APK's assets, for `std assets` (src/assets.rs). The app's asset manager outlives its
   activities, so the first activity's is kept. */
AAssetManager *uni_android_assets;

/* ---- output to the log ---- */

/* Standard output or standard error, going to the log. */
typedef struct {
    int fd;       /* the pipe's read end, its write end being file descriptor 1 or 2; -1 once
                     ended, or when it could not be made */
    int priority;
    char buf[8192 + 1];
    size_t have;  /* the bytes of a line not ended yet */
} uni_android_stream;

/* One thread takes both, standard output first, so that their lines reach the log in the order
   they were written (`uni_android_pump`). */
static uni_android_stream uni_android_out = {-1}, uni_android_err = {-1};
static int uni_android_wake[2] = {-1, -1}; /* a byte here tells the pump to send what is left and stop */
static pthread_t uni_android_thread;
static int uni_android_running, uni_android_done;
static pthread_mutex_t uni_android_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t uni_android_cond = PTHREAD_COND_INITIALIZER;

/* liblog takes an entry of at most 4068 bytes, with the tag and the priority in it. */
#define UNI_ANDROID_LINE (4000 - (int)sizeof UNI_ANDROID_TAG)

/* Logs `n` bytes of `s`, in entries short enough for the log, cut between characters. */
static void uni_android_log(int priority, char *s, size_t n) {
    while (n > 0) {
        size_t k = n;
        if (k > UNI_ANDROID_LINE) {
            k = UNI_ANDROID_LINE;
            while (k > 0 && ((unsigned char)s[k] & 0xC0) == 0x80) k--;
            if (k == 0) k = UNI_ANDROID_LINE;
        }
        char keep = s[k];
        s[k] = 0;
        __android_log_write(priority, UNI_ANDROID_TAG, s);
        s[k] = keep;
        s += k;
        n -= k;
    }
}

/* How many of the `n` bytes at `s` end with a whole character: a character cut by the buffer's
   end waits for the rest of it. */
static size_t uni_android_whole(const char *s, size_t n) {
    size_t j = n;
    while (j > 0 && n - j < 4 && ((unsigned char)s[j - 1] & 0xC0) == 0x80) j--;
    if (j == 0) return n;
    unsigned char lead = (unsigned char)s[j - 1];
    size_t len = lead >= 0xF0 ? 4 : lead >= 0xE0 ? 3 : lead >= 0xC0 ? 2 : 1;
    return n - (j - 1) >= len ? n : j - 1;
}

/* Takes what one stream's pipe holds and sends it to the log, a line at a time. A line not
   ended yet is sent once nothing more is waiting in the pipe, so a prompt written with
   `io.flush()` shows. The stream ends at the end of its pipe. */
static void uni_android_take(uni_android_stream *p) {
    static const size_t cap = 8192;
    ssize_t n = read(p->fd, p->buf + p->have, cap - p->have);
    if (n < 0 && errno == EINTR) return;
    if (n <= 0) {
        if (p->have) uni_android_log(p->priority, p->buf, p->have);
        p->have = 0;
        close(p->fd);
        p->fd = -1;
        return;
    }
    p->have += (size_t)n;
    size_t start = 0;
    for (size_t i = 0; i < p->have; i++) {
        if (p->buf[i] == '\n') {
            uni_android_log(p->priority, p->buf + start, i - start);
            start = i + 1;
        }
    }
    memmove(p->buf, p->buf + start, p->have - start);
    p->have -= start;
    struct pollfd more = {p->fd, POLLIN, 0};
    if (p->have == cap || (p->have > 0 && poll(&more, 1, 0) == 0)) {
        size_t k = uni_android_whole(p->buf, p->have);
        if (k == 0 && p->have == cap) k = p->have;
        if (k > 0) {
            uni_android_log(p->priority, p->buf, k);
            memmove(p->buf, p->buf + k, p->have - k);
            p->have -= k;
        }
    }
}

/* Sends what is written to standard output and standard error to the log. Standard output is
   taken first whenever it holds anything: what a program wrote there before a line of standard
   error (as the runtime flushes standard output before a panic's message) is in its pipe by the
   time that line is in the other, so it is logged first. Two threads, one a pipe, logged them in
   whatever order they woke. */
static void *uni_android_pump(void *arg) {
    (void)arg;
    uni_android_stream *out = &uni_android_out, *err = &uni_android_err;
    int stopping = 0;
    while (out->fd >= 0 || err->fd >= 0) {
        struct pollfd fds[3] = {{out->fd, POLLIN, 0}, {err->fd, POLLIN, 0}, {uni_android_wake[0], POLLIN, 0}};
        int r = poll(fds, stopping ? 2 : 3, stopping ? 0 : -1);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0 && stopping) break;
        if (!stopping && (fds[2].revents & POLLIN)) {
            /* Told to stop: take what the pipes still hold without waiting, then stop, even if
               a child process still holds their other ends. */
            stopping = 1;
            continue;
        }
        if (r <= 0) continue;
        if (fds[0].revents & (POLLIN | POLLHUP | POLLERR)) {
            uni_android_take(out);
        } else if (fds[1].revents & (POLLIN | POLLHUP | POLLERR)) {
            uni_android_take(err);
        }
    }
    if (out->have) uni_android_log(out->priority, out->buf, out->have);
    if (err->have) uni_android_log(err->priority, err->buf, err->have);
    pthread_mutex_lock(&uni_android_lock);
    uni_android_done = 1;
    pthread_cond_broadcast(&uni_android_cond);
    pthread_mutex_unlock(&uni_android_lock);
    return NULL;
}

/* Points file descriptor `fd` at a pipe whose other end goes to the log through `p`. Where that
   cannot be done, `fd` stays as Android left it (`/dev/null`). */
static void uni_android_to_log(int fd, uni_android_stream *p, int priority) {
    int ends[2];
    if (pipe2(ends, O_CLOEXEC) != 0) return;
    p->fd = ends[0];
    p->priority = priority;
    /* `dup2` leaves the new descriptor without close-on-exec, as standard output should be. */
    dup2(ends[1], fd);
    close(ends[1]);
}

/* Standard output and standard error go to the log, through one pump. */
static void uni_android_logging(void) {
    if (pipe2(uni_android_wake, O_CLOEXEC) != 0) return;
    uni_android_to_log(1, &uni_android_out, ANDROID_LOG_INFO);
    uni_android_to_log(2, &uni_android_err, ANDROID_LOG_WARN);
    uni_android_running = pthread_create(&uni_android_thread, NULL, uni_android_pump, NULL) == 0;
    if (!uni_android_running) {
        /* Nothing would read the pipes, and a full one would stop the program: back to
           `/dev/null`. */
        int null = open("/dev/null", O_WRONLY | O_CLOEXEC);
        if (null >= 0) {
            dup2(null, 1);
            dup2(null, 2);
            close(null);
        }
    }
}

/* Sends what is still in the pipes to the log, and stops the pump: at most `ms` milliseconds,
   so a child process holding the pipes cannot keep the app open. Descriptors 1 and 2 then go to
   `/dev/null`, so they are not free for the next file opened to take. */
static void uni_android_drain(int ms) {
    fflush(stdout);
    fflush(stderr);
    int null = open("/dev/null", O_WRONLY | O_CLOEXEC);
    if (null >= 0) {
        dup2(null, 1);
        dup2(null, 2);
        close(null);
    }
    if (uni_android_running) {
        char c = 0;
        (void)!write(uni_android_wake[1], &c, 1);
    }
    struct timespec until;
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_sec += ms / 1000;
    until.tv_nsec += (long)(ms % 1000) * 1000000L;
    if (until.tv_nsec >= 1000000000L) {
        until.tv_sec++;
        until.tv_nsec -= 1000000000L;
    }
    pthread_mutex_lock(&uni_android_lock);
    while (uni_android_running && !uni_android_done) {
        if (pthread_cond_timedwait(&uni_android_cond, &uni_android_lock, &until) == ETIMEDOUT) break;
    }
    pthread_mutex_unlock(&uni_android_lock);
}

/* Waits until the pipes hold nothing the pump has not read: at most `ms` milliseconds. */
static void uni_android_settle(int ms) {
    fflush(stdout);
    fflush(stderr);
    for (int waited = 0; waited < ms; waited += 10) {
        int out = 0, err = 0;
        if (uni_android_running && uni_android_out.fd >= 0) ioctl(uni_android_out.fd, FIONREAD, &out);
        if (uni_android_running && uni_android_err.fd >= 0) ioctl(uni_android_err.fd, FIONREAD, &err);
        if (out == 0 && err == 0) break;
        usleep(10000);
    }
    usleep(20000); /* for the pump to log what it took last */
}

/* ---- TLS clients ---- */

/* The Java machine of the app's process, from its first activity. */
static JavaVM *uni_android_vm;

#ifdef UNI_ATLS_OF
/* A program that makes a TLS connection (runtime_std.h, `UNI_JAVA_TLS`) loads dev.uni.net.UniTls
   (android/dev/uni/net/UniTls.java) as the first one starts, from `uni_android_tls_dex`. */
static pthread_once_t uni_android_tls_once = PTHREAD_ONCE_INIT;
static jclass uni_android_tls_class;
static jmethodID uni_android_tls_open;
static const char *uni_android_tls_problem = "the app has no Java machine";

/* `env` of the calling thread, attached to Java until `uni_android_detach` if it was not. */
static JNIEnv *uni_android_attach(int *attached) {
    JNIEnv *env = NULL;
    *attached = 0;
    if (!uni_android_vm) return NULL;
    if ((*uni_android_vm)->GetEnv(uni_android_vm, (void **)&env, JNI_VERSION_1_6) == JNI_OK) return env;
    env = NULL;
    if ((*uni_android_vm)->AttachCurrentThread(uni_android_vm, &env, NULL) != JNI_OK) return NULL;
    *attached = 1;
    return env;
}

static void JNICALL uni_android_tls_settled(JNIEnv *env, jclass cls, jlong session, jint state, jstring what) {
    (void)cls;
    const char *text = what ? (*env)->GetStringUTFChars(env, what, NULL) : NULL;
    uni_atls_settle((uni_atls *)(intptr_t)session, state, text);
    if (text) (*env)->ReleaseStringUTFChars(env, what, text);
}

static void JNICALL uni_android_tls_ended(JNIEnv *env, jclass cls, jlong session) {
    (void)env, (void)cls;
    uni_atls_unref((uni_atls *)(intptr_t)session);
}

static void uni_android_tls_load(void) {
    int attached;
    JNIEnv *env = uni_android_attach(&attached);
    if (!env) return;
    uni_android_tls_problem = "Java's TLS could not be loaded";
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jobject dex = (*env)->NewDirectByteBuffer(env, (void *)uni_android_tls_dex, sizeof uni_android_tls_dex);
        jclass loaders = (*env)->FindClass(env, "dalvik/system/InMemoryDexClassLoader");
        jmethodID make = loaders ? (*env)->GetMethodID(env, loaders, "<init>", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V") : NULL;
        jobject loader = dex && make ? (*env)->NewObject(env, loaders, make, dex, NULL) : NULL;
        jmethodID load = loader ? (*env)->GetMethodID(env, loaders, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;") : NULL;
        jclass cls = load ? (*env)->CallObjectMethod(env, loader, load, (*env)->NewStringUTF(env, "dev.uni.net.UniTls")) : NULL;
        JNINativeMethod natives[] = {
            {"settled", "(JILjava/lang/String;)V", (void *)uni_android_tls_settled},
            {"ended", "(J)V", (void *)uni_android_tls_ended},
        };
        if (cls && !(*env)->ExceptionCheck(env) && (*env)->RegisterNatives(env, cls, natives, 2) == 0) {
            uni_android_tls_open = (*env)->GetStaticMethodID(env, cls, "open", "(IIJLjava/lang/String;I[BZLjava/lang/String;)V");
            if (uni_android_tls_open) uni_android_tls_class = (*env)->NewGlobalRef(env, cls);
        }
        if ((*env)->ExceptionCheck(env)) {
            (*env)->ExceptionDescribe(env);
            (*env)->ExceptionClear(env);
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    if (attached) (*uni_android_vm)->DetachCurrentThread(uni_android_vm);
}

static const char *uni_android_tls(int server, int program, void *session, const char *host, int check, const uint8_t *trusted, int64_t trusted_len, bool only, const char *alpn) {
    pthread_once(&uni_android_tls_once, uni_android_tls_load);
    int attached;
    JNIEnv *env = uni_android_tls_class ? uni_android_attach(&attached) : NULL;
    if (!env) return uni_android_tls_problem;
    const char *why = "Java's TLS could not start a thread";
    if ((*env)->PushLocalFrame(env, 8) == 0) {
        jstring to = (*env)->NewStringUTF(env, host), protocols = alpn ? (*env)->NewStringUTF(env, alpn) : NULL;
        jbyteArray pem = trusted_len ? (*env)->NewByteArray(env, (jsize)trusted_len) : NULL;
        if (pem) (*env)->SetByteArrayRegion(env, pem, 0, (jsize)trusted_len, (const jbyte *)trusted);
        if (!(*env)->ExceptionCheck(env)) {
            (*env)->CallStaticVoidMethod(env, uni_android_tls_class, uni_android_tls_open, (jint)server, (jint)program, (jlong)(intptr_t)session, to, (jint)check, pem, (jboolean)only, protocols);
            if (!(*env)->ExceptionCheck(env)) why = NULL;
        }
        (*env)->ExceptionClear(env);
        (*env)->PopLocalFrame(env, NULL);
    }
    if (attached) (*uni_android_vm)->DetachCurrentThread(uni_android_vm);
    return why;
}
#endif

/* ---- the activity ---- */

int main(int argc, char **argv);

/* What std/native/ui_android.c has for the activity: null in a program without `std ui`. */
__attribute__((weak)) void uni_android_ui_created(ANativeActivity *activity);
__attribute__((weak)) void uni_android_ui_destroyed(ANativeActivity *activity);
__attribute__((weak)) int uni_android_ui_input(ANativeActivity *activity, const AInputEvent *event);

/* The activity showing now, if any. Guarded by `uni_android_lock`, as is `ending`. */
static ANativeActivity *uni_android_activity;
static int uni_android_ending;
static volatile int uni_android_code = 101;

/* For C of the app's own (`[native.target.android]`), which calls Android's Java with it: the
   activity showing now, or NULL between two of them. Its `clazz` is the activity itself, whose
   class loader knows the classes of `[app.android] code`. */
ANativeActivity *uni_android_app(void) {
    pthread_mutex_lock(&uni_android_lock);
    ANativeActivity *activity = uni_android_activity;
    pthread_mutex_unlock(&uni_android_lock);
    return activity;
}

/* Ends the program: the log gets what was printed, the activity is finished, and the process
   ends when Android has destroyed it (or after five seconds). Never returns. */
static void uni_android_end(int code) {
    pthread_mutex_lock(&uni_android_lock);
    if (uni_android_ending) {
        /* Another thread is ending the program already. */
        pthread_mutex_unlock(&uni_android_lock);
        for (;;) pause();
    }
    uni_android_ending = 1;
    uni_android_code = code;
    pthread_mutex_unlock(&uni_android_lock);
    uni_android_drain(2000);
    pthread_mutex_lock(&uni_android_lock);
    ANativeActivity *activity = uni_android_activity;
    if (activity) ANativeActivity_finish(activity);
    pthread_mutex_unlock(&uni_android_lock);
    /* `uni_android_destroyed` ends the process when the finished activity is destroyed. */
    if (activity) sleep(5);
    _exit(code);
}

/* `exit` from a panic, `os.exit` or running out of memory, on any of the program's threads. */
static void uni_android_at_exit(void) {
    uni_android_end(uni_android_code);
}

static void *uni_android_run(void *arg) {
    (void)arg;
    static char name[] = UNI_ANDROID_TAG;
    char *argv[] = {name, NULL};
    int code = main(1, argv);
    uni_android_end(code);
    return NULL;
}

/* Whether the activity is going away for good (Back, or the app closed) rather than being made
   again for a new configuration. */
static int uni_android_finishing(ANativeActivity *activity) {
    JNIEnv *env = activity->env;
    int finishing = 1;
    jclass cls = (*env)->GetObjectClass(env, activity->clazz);
    jmethodID is_finishing = cls ? (*env)->GetMethodID(env, cls, "isFinishing", "()Z") : NULL;
    if (is_finishing) finishing = (*env)->CallBooleanMethod(env, activity->clazz, is_finishing) ? 1 : 0;
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        finishing = 1;
    }
    if (cls) (*env)->DeleteLocalRef(env, cls);
    return finishing;
}

static void uni_android_destroyed(ANativeActivity *activity) {
    if (uni_android_ui_destroyed) uni_android_ui_destroyed(activity);
    pthread_mutex_lock(&uni_android_lock);
    if (uni_android_activity == activity) uni_android_activity = NULL;
    int ending = uni_android_ending;
    int code = uni_android_code;
    pthread_mutex_unlock(&uni_android_lock);
    if (ending) _exit(code); /* the program has ended, and its activity with it */
    if (!uni_android_finishing(activity)) return; /* made again: the program goes on */
    /* Closed while the program runs: what it printed reaches the log, and it is asked to stop. */
    uni_android_settle(500);
    kill(getpid(), SIGTERM);
}

/* Answers the window's input: the program's window takes what it handles, and without one Back
   finishes the activity. Everything else is left to Android (volume keys still work). */
static int uni_android_input(int fd, int events, void *data) {
    (void)fd;
    (void)events;
    AInputQueue *queue = (AInputQueue *)data;
    AInputEvent *event = NULL;
    while (AInputQueue_getEvent(queue, &event) >= 0) {
        if (AInputQueue_preDispatchEvent(queue, event)) continue;
        int handled = 0;
        if (uni_android_ui_input && uni_android_activity && uni_android_ui_input(uni_android_activity, event)) {
            handled = 1;
        } else if (AInputEvent_getType(event) == AINPUT_EVENT_TYPE_KEY && AKeyEvent_getKeyCode(event) == AKEYCODE_BACK) {
            handled = 1;
            if (AKeyEvent_getAction(event) == AKEY_EVENT_ACTION_UP) {
                pthread_mutex_lock(&uni_android_lock);
                if (uni_android_activity) ANativeActivity_finish(uni_android_activity);
                pthread_mutex_unlock(&uni_android_lock);
            }
        }
        AInputQueue_finishEvent(queue, event, handled);
    }
    return 1;
}

static void uni_android_input_created(ANativeActivity *activity, AInputQueue *queue) {
    (void)activity;
    AInputQueue_attachLooper(queue, ALooper_forThread(), 1, uni_android_input, queue);
}

static void uni_android_input_destroyed(ANativeActivity *activity, AInputQueue *queue) {
    (void)activity;
    AInputQueue_detachLooper(queue);
}

/* Paints the window black. Android shows a window, and sends it touch and keys, only once
   something has been drawn in it; a program with `std ui` draws there itself, and has to be the
   only one that does (a window once locked to be painted here takes no swapchain). */
static void uni_android_paint(ANativeActivity *activity, ANativeWindow *window) {
    (void)activity;
    ANativeWindow_setBuffersGeometry(window, 0, 0, WINDOW_FORMAT_RGBX_8888);
    ANativeWindow_Buffer buffer;
    if (ANativeWindow_lock(window, &buffer, NULL) != 0) return;
    if (buffer.format == WINDOW_FORMAT_RGBA_8888 || buffer.format == WINDOW_FORMAT_RGBX_8888) {
        for (int32_t y = 0; y < buffer.height; y++) {
            uint32_t *row = (uint32_t *)buffer.bits + (size_t)y * (size_t)buffer.stride;
            for (int32_t x = 0; x < buffer.width; x++) row[x] = 0xFF000000u;
        }
    } else if (buffer.format == WINDOW_FORMAT_RGB_565) {
        for (int32_t y = 0; y < buffer.height; y++) memset((uint16_t *)buffer.bits + (size_t)y * (size_t)buffer.stride, 0, (size_t)buffer.width * 2);
    }
    ANativeWindow_unlockAndPost(window);
}

/* Files that are only needed for a while go in the app's cache folder, next to its own folder;
   Android has no `/tmp`. */
static void uni_android_temp(const char *own) {
    char path[4096];
    const char *slash = strrchr(own, '/');
    if (slash && (size_t)(slash - own) + sizeof "/cache" < sizeof path) {
        memcpy(path, own, (size_t)(slash - own));
        strcpy(path + (slash - own), "/cache");
    } else if (strlen(own) + sizeof "/tmp" < sizeof path) {
        strcpy(path, own);
        strcat(path, "/tmp");
    } else {
        return;
    }
    if (mkdir(path, 0700) == 0 || errno == EEXIST) setenv("TMPDIR", path, 0);
}

/* Environment variables for the next time the app opens, where nothing starts it from a shell:
   `adb shell setprop debug.uni.env UNI_UI_TRACE=1,UNI_UI_FPS=1`. */
static void uni_android_environment(void) {
    char all[PROP_VALUE_MAX] = "";
    __system_property_get("debug.uni.env", all);
    for (char *rest = all, *one; (one = strsep(&rest, ","));) {
        char *is = strchr(one, '=');
        if (!is) continue;
        *is = 0;
        setenv(one, is + 1, 1);
    }
}

__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *activity, void *saved, size_t saved_size) {
    (void)saved;
    (void)saved_size;
    activity->callbacks->onDestroy = uni_android_destroyed;
    activity->callbacks->onInputQueueCreated = uni_android_input_created;
    activity->callbacks->onInputQueueDestroyed = uni_android_input_destroyed;
    if (uni_android_ui_created) {
        uni_android_ui_created(activity);
    } else {
        activity->callbacks->onNativeWindowCreated = uni_android_paint;
        activity->callbacks->onNativeWindowResized = uni_android_paint;
        activity->callbacks->onNativeWindowRedrawNeeded = uni_android_paint;
    }
    pthread_mutex_lock(&uni_android_lock);
    uni_android_activity = activity;
    static int started;
    int again = started;
    started = 1;
    /* An activity made again after the program ended goes too. */
    if (again && uni_android_ending) ANativeActivity_finish(activity);
    pthread_mutex_unlock(&uni_android_lock);
    if (again) return;
    uni_android_assets = activity->assetManager;
    uni_android_environment();
    uni_android_vm = activity->vm;
    /* Files the program writes go in the app's own folder; the current folder is `/`. */
    if (activity->internalDataPath) {
        mkdir(activity->internalDataPath, 0700);
        if (chdir(activity->internalDataPath) == 0) setenv("HOME", activity->internalDataPath, 1);
        uni_android_temp(activity->internalDataPath);
    }
    uni_android_logging();
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IOLBF, 0);
    atexit(uni_android_at_exit);
    /* The stack a program's main thread has elsewhere: a thread's is 1 MB on Android. */
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setstacksize(&attr, 8 << 20);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    pthread_t t;
    int failed = pthread_create(&t, &attr, uni_android_run, NULL);
    pthread_attr_destroy(&attr);
    if (failed) {
        __android_log_print(ANDROID_LOG_ERROR, UNI_ANDROID_TAG, "cannot start the program: %s", strerror(failed));
        pthread_mutex_lock(&uni_android_lock);
        uni_android_ending = 1;
        ANativeActivity_finish(activity);
        pthread_mutex_unlock(&uni_android_lock);
    }
}
