
/* ---------- an Android app (`uni build --app --target android`) ----------

   The program is `lib/<abi>/libmain.so` in the APK, and the app's activity is Android's own
   NativeActivity, which loads it and calls `ANativeActivity_onCreate` on the app's main thread
   (src/apk.rs). That returns at once: the program's `main` runs on a thread of its own, with
   what it prints going to the log (`adb logcat -s TAG`), in the folder that is the app's own,
   and reading its assets from the APK. When `main` returns, the activity is finished and then
   the app's process ends with `main`'s exit code, as a command-line program's does: ending it
   while the activity is still showing would look to Android like a crash, and Android would
   open the app again. */
#include <android/asset_manager.h>
#include <android/log.h>
#include <android/native_activity.h>
#include <errno.h>
#include <pthread.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef UNI_ANDROID_TAG
#define UNI_ANDROID_TAG "uni"
#endif

/* The APK's assets, for `std assets` (src/assets.rs). */
AAssetManager *uni_android_assets;

typedef struct {
    int fd;
    int priority;
    pthread_t thread;
    int running;
} uni_android_pipe;

static uni_android_pipe uni_android_out, uni_android_err;

/* Sends what is written to one end of a pipe to the log, a line at a time. */
static void *uni_android_pump(void *arg) {
    uni_android_pipe *p = (uni_android_pipe *)arg;
    char buf[4096];
    size_t have = 0;
    for (;;) {
        ssize_t n = read(p->fd, buf + have, sizeof buf - 1 - have);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) {
            if (have) {
                buf[have] = 0;
                __android_log_write(p->priority, UNI_ANDROID_TAG, buf);
            }
            return NULL;
        }
        have += (size_t)n;
        size_t start = 0;
        for (size_t i = 0; i < have; i++) {
            if (buf[i] == '\n') {
                buf[i] = 0;
                __android_log_write(p->priority, UNI_ANDROID_TAG, buf + start);
                start = i + 1;
            }
        }
        if (start == 0 && have == sizeof buf - 1) {
            /* A line longer than the buffer goes in pieces. */
            buf[have] = 0;
            __android_log_write(p->priority, UNI_ANDROID_TAG, buf);
            have = 0;
        } else if (start > 0) {
            memmove(buf, buf + start, have - start);
            have -= start;
        }
    }
}

/* Points file descriptor `fd` at a pipe whose other end goes to the log. */
static void uni_android_to_log(int fd, uni_android_pipe *p, int priority) {
    int ends[2];
    if (pipe(ends) != 0) return;
    dup2(ends[1], fd);
    close(ends[1]);
    p->fd = ends[0];
    p->priority = priority;
    p->running = pthread_create(&p->thread, NULL, uni_android_pump, p) == 0;
}

int main(int argc, char **argv);

static ANativeActivity *uni_android_activity;
static volatile int uni_android_code;

/* The activity is gone: finished when `main` returned, or closed by the person using the app
   (Back) while the program was running. Either way the program ends with it. */
static void uni_android_destroyed(ANativeActivity *activity) {
    (void)activity;
    _exit(uni_android_code);
}

static void *uni_android_run(void *arg) {
    (void)arg;
    static char name[] = UNI_ANDROID_TAG;
    char *argv[] = {name, NULL};
    int code = main(1, argv);
    uni_android_code = code;
    fflush(stdout);
    fflush(stderr);
    /* What was printed reaches the log before the process ends: closing the pipes ends the
       threads that read them. */
    close(1);
    close(2);
    if (uni_android_out.running) pthread_join(uni_android_out.thread, NULL);
    if (uni_android_err.running) pthread_join(uni_android_err.thread, NULL);
    /* Android destroys the finished activity, and `uni_android_destroyed` ends the process; if
       that has not happened in five seconds, it ends here. */
    ANativeActivity_finish(uni_android_activity);
    sleep(5);
    _exit(code);
}

__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *activity, void *saved, size_t saved_size) {
    (void)saved;
    (void)saved_size;
    /* An activity made again in the same process, as when the screen turns, finds the
       program running. */
    static int started;
    if (started) return;
    started = 1;
    uni_android_activity = activity;
    activity->callbacks->onDestroy = uni_android_destroyed;
    uni_android_assets = activity->assetManager;
    /* Files the program writes go in the app's own folder; the current folder is `/`. */
    if (activity->internalDataPath) {
        mkdir(activity->internalDataPath, 0700);
        if (chdir(activity->internalDataPath) == 0) setenv("HOME", activity->internalDataPath, 1);
    }
    uni_android_to_log(1, &uni_android_out, ANDROID_LOG_INFO);
    uni_android_to_log(2, &uni_android_err, ANDROID_LOG_WARN);
    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IONBF, 0);
    /* The stack a program's main thread has elsewhere: a thread's is 1 MB on Android. */
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setstacksize(&attr, 8 << 20);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    pthread_t t;
    pthread_create(&t, &attr, uni_android_run, NULL);
    pthread_attr_destroy(&attr);
}
