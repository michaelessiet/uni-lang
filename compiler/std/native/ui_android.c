/* The window of a `std ui` program on Android (compiler/std/ui/host.android.uni): what the
 * activity's own thread hears, handed to the program's.
 *
 * An app's activity is Android's NativeActivity (compiler/src/android_app.c): Android calls it
 * on the app's main thread with the window, its size, the touches and the keys, while the
 * program runs on a thread of its own. Here each call becomes an event in a queue, and a byte
 * in `ui_wake` wakes the program's thread, which waits in a looper of its own on that, on the
 * async loop's wake pipe and on the display's refresh (`AChoreographer`). Two calls wait for
 * the program: the window going away, until the program has let it go, and the window asked to
 * be drawn again, until it was drawn, so that turning the phone shows no empty frame. Both
 * waits have an end, so that a program busy with something else is not taken for stuck.
 *
 * Only an app has an activity (`-DUNI_ANDROID_APP`); a command-line program built for Android
 * has no window, and `uni_android_ui_open` says so. Without `std ui` in the program none of
 * this is linked, and android_app.c paints the window black as it did. */
#include <stdint.h>

/* What an event is, as host.android.uni numbers them. */
enum {
    EV_WINDOW = 1,  /* the window was made, or goes away: `uni_android_ui_window` gives it */
    EV_SIZE,        /* its size, its edges, the keyboard or the configuration changed */
    EV_REDRAW,      /* a frame is wanted now; `id` is its number for `uni_android_ui_drawn` */
    EV_DOWN,        /* a finger: `id`, and where it is in the window's pixels */
    EV_MOVE,
    EV_UP,
    EV_CANCEL,
    EV_BACK,
    EV_KEY,         /* a key pressed: `id` its code, `a` the modifiers, `b` its character */
    EV_ACTIVE,      /* `id`: whether the window has the focus */
    EV_VISIBLE,     /* `id`: whether the activity is on screen */
    EV_TYPED,       /* the field's whole text after the keyboard's edit `id`, its selection's ends
                     * in `a` and `b`, and the field's number in `c` */
    EV_PLAIN,       /* text typed where it is taken as it comes */
    EV_MENU_GONE,   /* the edit menu asked for as `id` went by itself */
    EV_SPOKEN,      /* TalkBack asks `a` of the element numbered `id` */
};

/* What `uni_android_ui_state` fills, in this order. */
enum { ST_WIDTH, ST_HEIGHT, ST_DENSITY, ST_DARK, ST_TOP, ST_LEFT, ST_BOTTOM, ST_RIGHT, ST_KEYBOARD, ST_TEXT, ST_STILL, ST_SPOKEN, ST_COUNT };

#if defined(UNI_ANDROID_APP)

#include <android/asset_manager.h>
#include <android/choreographer.h>
#include <android/configuration.h>
#include <android/font.h>
#include <android/font_matcher.h>
#include <android/input.h>
#include <android/keycodes.h>
#include <android/log.h>
#include <android/looper.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <time.h>
#include <unistd.h>

#include "ui_android_dex.h"

typedef struct {
    int32_t kind, id;
    double a, b, c;
    char *text;     /* `len` bytes, freed once the event after it is taken */
    int64_t len;
} ui_event;

static pthread_mutex_t ui_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ui_cond = PTHREAD_COND_INITIALIZER;

/* Everything below is guarded by `ui_lock`. */
static int ui_open;                 /* the program runs a window (`uni_android_ui_open`) */
static int ui_wake = -1;            /* an eventfd: an event waits */
static ui_event *ui_events;         /* a ring of `ui_cap` events, `ui_have` of them from `ui_at` */
static int ui_at, ui_have, ui_cap;
static ANativeActivity *ui_activity;
static ANativeWindow *ui_window;    /* the activity's window now, or null */
static ANativeWindow *ui_held;      /* the one the program draws in, with a reference of its own */
static int32_t ui_asked, ui_drawn;  /* the numbers of the last redraw asked for, and done */
static double ui_state[ST_COUNT] = {[ST_DENSITY] = 1, [ST_TEXT] = 1};

static int ui_bars_dark = -1;       /* as the system's bars were last told; the main thread's */

/* ---- The events, from the main thread. */

static void ui_push_locked(ui_event e) {
    if (!ui_open) {
        free(e.text);
        return;
    }
    /* A finger's moves that the program has not taken yet are one move, to where it is now. */
    if (e.kind == EV_MOVE) {
        for (int i = ui_have - 1; i >= 0; i--) {
            ui_event *last = &ui_events[(ui_at + i) % ui_cap];
            if (last->kind != EV_MOVE) break;
            if (last->id == e.id) {
                *last = e;
                return;
            }
        }
    }
    if (ui_have == ui_cap) {
        int cap = ui_cap ? ui_cap * 2 : 64;
        ui_event *more = malloc((size_t)cap * sizeof *more);
        if (!more) {
            free(e.text);
            return;
        }
        for (int i = 0; i < ui_have; i++) more[i] = ui_events[(ui_at + i) % ui_cap];
        free(ui_events);
        ui_events = more;
        ui_at = 0;
        ui_cap = cap;
    }
    ui_events[(ui_at + ui_have++) % ui_cap] = e;
    uint64_t one = 1;
    (void)!write(ui_wake, &one, sizeof one);
}

static void ui_push(ui_event e) {
    pthread_mutex_lock(&ui_lock);
    ui_push_locked(e);
    pthread_mutex_unlock(&ui_lock);
}

/* The time `ms` milliseconds from now, for `pthread_cond_timedwait`. */
static struct timespec ui_until(int ms) {
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    t.tv_sec += ms / 1000;
    t.tv_nsec += (long)(ms % 1000) * 1000000L;
    if (t.tv_nsec >= 1000000000L) {
        t.tv_sec++;
        t.tv_nsec -= 1000000000L;
    }
    return t;
}

/* ---- What the activity says of the window, read on the main thread. */

/* Calls an object's method that takes nothing and gives an object, or null. */
static jobject ui_get(JNIEnv *env, jobject o, const char *name, const char *sig) {
    if (!o) return NULL;
    jclass cls = (*env)->GetObjectClass(env, o);
    jmethodID m = (*env)->GetMethodID(env, cls, name, sig);
    jobject r = m ? (*env)->CallObjectMethod(env, o, m) : NULL;
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        r = NULL;
    }
    (*env)->DeleteLocalRef(env, cls);
    return r;
}

/* As `ui_get`, for a method that gives an `int`. */
static int ui_get_int(JNIEnv *env, jobject o, const char *name) {
    if (!o) return 0;
    jclass cls = (*env)->GetObjectClass(env, o);
    jmethodID m = (*env)->GetMethodID(env, cls, name, "()I");
    int r = m ? (*env)->CallIntMethod(env, o, m) : 0;
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        r = 0;
    }
    (*env)->DeleteLocalRef(env, cls);
    return r;
}

static int ui_most(int a, int b) { return a > b ? a : b; }

/* The edges the system's bars, a camera in the screen and the keyboard cover, in pixels: the
 * bars' own (stable) insets, and the keyboard's as what the window's insets have over them. */
static void ui_read_insets(ANativeActivity *activity, double out[ST_COUNT]) {
    JNIEnv *env = activity->env;
    if ((*env)->PushLocalFrame(env, 16) != 0) {
        (*env)->ExceptionClear(env);
        return;
    }
    jobject window = ui_get(env, activity->clazz, "getWindow", "()Landroid/view/Window;");
    jobject decor = ui_get(env, window, "getDecorView", "()Landroid/view/View;");
    jobject insets = ui_get(env, decor, "getRootWindowInsets", "()Landroid/view/WindowInsets;");
    if (insets) {
        jobject cutout = ui_get(env, insets, "getDisplayCutout", "()Landroid/view/DisplayCutout;");
        int bottom = ui_get_int(env, insets, "getSystemWindowInsetBottom");
        int bar = ui_get_int(env, insets, "getStableInsetBottom");
        out[ST_TOP] = ui_most(ui_get_int(env, insets, "getSystemWindowInsetTop"), ui_get_int(env, cutout, "getSafeInsetTop"));
        out[ST_LEFT] = ui_most(ui_get_int(env, insets, "getSystemWindowInsetLeft"), ui_get_int(env, cutout, "getSafeInsetLeft"));
        out[ST_RIGHT] = ui_most(ui_get_int(env, insets, "getSystemWindowInsetRight"), ui_get_int(env, cutout, "getSafeInsetRight"));
        out[ST_BOTTOM] = ui_most(bottom < bar ? bottom : bar, ui_get_int(env, cutout, "getSafeInsetBottom"));
        out[ST_KEYBOARD] = bottom > bar ? bottom : 0;
    }
    (*env)->PopLocalFrame(env, NULL);
}

/* The window goes behind the system's bars, which draw over it with nothing of their own behind
 * them: the program hears what they cover (`ui_read_insets`). Their icons are dark on a light
 * window and light on a dark one. */
static void ui_bars(ANativeActivity *activity, int dark) {
    JNIEnv *env = activity->env;
    if ((*env)->PushLocalFrame(env, 16) != 0) {
        (*env)->ExceptionClear(env);
        return;
    }
    jobject window = ui_get(env, activity->clazz, "getWindow", "()Landroid/view/Window;");
    jobject decor = ui_get(env, window, "getDecorView", "()Landroid/view/View;");
    if (window && decor) {
        /* LAYOUT_STABLE, LAYOUT_HIDE_NAVIGATION and LAYOUT_FULLSCREEN, then LIGHT_STATUS_BAR
         * and LIGHT_NAVIGATION_BAR. */
        int flags = 0x100 | 0x200 | 0x400 | (dark ? 0 : 0x2000 | 0x10);
        jmethodID set = (*env)->GetMethodID(env, (*env)->GetObjectClass(env, decor), "setSystemUiVisibility", "(I)V");
        if (set) (*env)->CallVoidMethod(env, decor, set, (jint)flags);
        if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
        jclass cls = (*env)->GetObjectClass(env, window);
        const char *names[] = {"setStatusBarColor", "setNavigationBarColor"};
        for (int i = 0; i < 2; i++) {
            jmethodID color = (*env)->GetMethodID(env, cls, names[i], "(I)V");
            if (color) (*env)->CallVoidMethod(env, window, color, (jint)0);
            if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
        }
    }
    (*env)->PopLocalFrame(env, NULL);
}

static jclass ui_input; /* dev.uni.ui.UniInput, or null */

/* How large the person reads, and whether what moves is to keep still (UniInput.system). */
static void ui_read_system(ANativeActivity *activity, double now[ST_COUNT]) {
    JNIEnv *env = activity->env;
    if (!ui_input) return;
    jmethodID ask = (*env)->GetStaticMethodID(env, ui_input, "system", "(Landroid/app/Activity;)[F");
    jfloatArray a = ask ? (*env)->CallStaticObjectMethod(env, ui_input, ask, activity->clazz) : NULL;
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        return;
    }
    jfloat got[2] = {1, 0};
    if (a) (*env)->GetFloatArrayRegion(env, a, 0, 2, got);
    (*env)->DeleteLocalRef(env, a);
    /* Java's is a float: 1.3 as it was set, not 1.2999999523. */
    now[ST_TEXT] = got[0] > 0 ? (double)(int)(got[0] * 1000 + 0.5) / 1000 : 1;
    now[ST_STILL] = got[1];
}

/* Reads it all again, and tells the program when something changed. */
static void ui_read(ANativeActivity *activity) {
    pthread_mutex_lock(&ui_lock);
    double now[ST_COUNT];
    memcpy(now, ui_state, sizeof now);
    ANativeWindow *window = ui_window;
    pthread_mutex_unlock(&ui_lock);
    if (window) {
        now[ST_WIDTH] = ANativeWindow_getWidth(window);
        now[ST_HEIGHT] = ANativeWindow_getHeight(window);
    }
    AConfiguration *config = AConfiguration_new();
    AConfiguration_fromAssetManager(config, activity->assetManager);
    int density = AConfiguration_getDensity(config);
    if (density > 0 && density < ACONFIGURATION_DENSITY_ANY) now[ST_DENSITY] = density / 160.0;
    now[ST_DARK] = AConfiguration_getUiModeNight(config) == ACONFIGURATION_UI_MODE_NIGHT_YES;
    AConfiguration_delete(config);
    if (now[ST_DARK] != ui_bars_dark) {
        ui_bars_dark = (int)now[ST_DARK];
        ui_bars(activity, ui_bars_dark);
    }
    ui_read_insets(activity, now);
    ui_read_system(activity, now);
    pthread_mutex_lock(&ui_lock);
    if (memcmp(now, ui_state, sizeof now) != 0) {
        memcpy(ui_state, now, sizeof now);
        ui_push_locked((ui_event){.kind = EV_SIZE});
    }
    pthread_mutex_unlock(&ui_lock);
}

/* ---- The activity's calls, on the main thread. */

static void ui_window_created(ANativeActivity *activity, ANativeWindow *window) {
    pthread_mutex_lock(&ui_lock);
    ui_window = window;
    ui_push_locked((ui_event){.kind = EV_WINDOW});
    pthread_mutex_unlock(&ui_lock);
    ui_read(activity);
}

static void ui_window_destroyed(ANativeActivity *activity, ANativeWindow *window) {
    (void)activity;
    struct timespec until = ui_until(2000);
    pthread_mutex_lock(&ui_lock);
    if (ui_window == window) ui_window = NULL;
    ui_push_locked((ui_event){.kind = EV_WINDOW});
    while (ui_held == window) {
        if (pthread_cond_timedwait(&ui_cond, &ui_lock, &until) == ETIMEDOUT) break;
    }
    pthread_mutex_unlock(&ui_lock);
}

static void ui_window_resized(ANativeActivity *activity, ANativeWindow *window) {
    (void)window;
    ui_read(activity);
}

/* Android shows the window once this returns: it waits for a frame of the window as it is. */
static void ui_window_redraw(ANativeActivity *activity, ANativeWindow *window) {
    ui_read(activity);
    struct timespec until = ui_until(1000);
    pthread_mutex_lock(&ui_lock);
    if (ui_open) {
        int32_t asked = ++ui_asked;
        ui_push_locked((ui_event){.kind = EV_REDRAW, .id = asked});
        while (ui_drawn < asked && ui_window == window) {
            if (pthread_cond_timedwait(&ui_cond, &ui_lock, &until) == ETIMEDOUT) break;
        }
    }
    pthread_mutex_unlock(&ui_lock);
}

static void ui_content_rect(ANativeActivity *activity, const ARect *rect) {
    (void)rect;
    ui_read(activity);
}

static void ui_configuration(ANativeActivity *activity) { ui_read(activity); }

static void ui_focus(ANativeActivity *activity, int focused) {
    ui_read(activity);
    ui_push((ui_event){.kind = EV_ACTIVE, .id = focused ? 1 : 0});
}

static void ui_started(ANativeActivity *activity) {
    (void)activity;
    ui_push((ui_event){.kind = EV_VISIBLE, .id = 1});
}

static void ui_stopped(ANativeActivity *activity) {
    (void)activity;
    ui_push((ui_event){.kind = EV_VISIBLE, .id = 0});
}

/* ---- The on-screen keyboard and the clipboard: UniInput.java, which Android's keyboards talk
 * to, loaded from the program. Without it (should it ever not load) the window has no on-screen
 * keyboard, and the log says why. */

static JavaVM *ui_vm;
static jclass ui_spoken; /* dev.uni.ui.UniSpoken */
static jmethodID ui_spoken_row, ui_spoken_hover;
static jmethodID ui_input_state, ui_input_show, ui_input_copy, ui_input_paste, ui_input_menu, ui_input_no_menu;

/* A byte array's bytes, in memory of their own, and how many in `len`. */
static char *ui_bytes(JNIEnv *env, jbyteArray from, int64_t *len) {
    jsize n = (*env)->GetArrayLength(env, from);
    char *out = malloc((size_t)n + 1);
    *len = out ? n : 0;
    if (out) (*env)->GetByteArrayRegion(env, from, 0, n, (jbyte *)out);
    return out;
}

static void JNICALL ui_java_typed(JNIEnv *env, jclass cls, jbyteArray text, jint from, jint to, jint serial, jint field) {
    (void)cls;
    ui_event e = {.kind = EV_TYPED, .id = serial, .a = from, .b = to, .c = field};
    e.text = ui_bytes(env, text, &e.len);
    ui_push(e);
}

static void JNICALL ui_java_plain(JNIEnv *env, jclass cls, jbyteArray text) {
    (void)cls;
    ui_event e = {.kind = EV_PLAIN};
    e.text = ui_bytes(env, text, &e.len);
    ui_push(e);
}

static void JNICALL ui_java_key(JNIEnv *env, jclass cls, jint code) {
    (void)env, (void)cls;
    ui_push((ui_event){.kind = EV_KEY, .id = code});
}

static void JNICALL ui_java_menu_gone(JNIEnv *env, jclass cls, jint asked) {
    (void)env, (void)cls;
    ui_push((ui_event){.kind = EV_MENU_GONE, .id = asked});
}

static void JNICALL ui_java_insets(JNIEnv *env, jclass cls) {
    (void)env, (void)cls;
    /* On the main thread, where the activity goes away too. */
    if (ui_activity) ui_read(ui_activity);
}

/* Whether anybody listens: TalkBack, or another that reads the screen. Each time it begins has a
 * number of its own, as the view that holds the row may be another activity's. */
static void JNICALL ui_java_listens(JNIEnv *env, jclass cls, jboolean on) {
    (void)env, (void)cls;
    static int begun;
    pthread_mutex_lock(&ui_lock);
    double now = on ? ++begun : 0;
    if (ui_state[ST_SPOKEN] != now) {
        ui_state[ST_SPOKEN] = now;
        ui_push_locked((ui_event){.kind = EV_SIZE});
    }
    pthread_mutex_unlock(&ui_lock);
}

static void JNICALL ui_java_asked(JNIEnv *env, jclass cls, jint id, jint what) {
    (void)env, (void)cls;
    ui_push((ui_event){.kind = EV_SPOKEN, .id = id, .a = what});
}

/* Says why the class did not load, with Java's own words for it. */
static void ui_input_failed(JNIEnv *env, const char *what) {
    __android_log_print(ANDROID_LOG_ERROR, "uni", "ui: no on-screen keyboard: %s", what);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionDescribe(env);
        (*env)->ExceptionClear(env);
    }
}

/* Loads the class, once, and puts its view in the activity's window. */
static void ui_input_made(ANativeActivity *activity) {
    JNIEnv *env = activity->env;
    ui_vm = activity->vm;
    if ((*env)->PushLocalFrame(env, 16) != 0) {
        (*env)->ExceptionClear(env);
        return;
    }
    if (!ui_input) {
        jobject dex = (*env)->NewDirectByteBuffer(env, (void *)uni_android_dex, sizeof uni_android_dex);
        jclass loaders = (*env)->FindClass(env, "dalvik/system/InMemoryDexClassLoader");
        jmethodID make = loaders ? (*env)->GetMethodID(env, loaders, "<init>", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V") : NULL;
        jobject parent = ui_get(env, activity->clazz, "getClassLoader", "()Ljava/lang/ClassLoader;");
        jobject loader = dex && make ? (*env)->NewObject(env, loaders, make, dex, parent) : NULL;
        jmethodID load = loader ? (*env)->GetMethodID(env, loaders, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;") : NULL;
        jclass cls = load ? (*env)->CallObjectMethod(env, loader, load, (*env)->NewStringUTF(env, "dev.uni.ui.UniInput")) : NULL;
        if (!cls || (*env)->ExceptionCheck(env)) {
            ui_input_failed(env, "its class does not load");
        } else {
            JNINativeMethod natives[] = {
                {"typed", "([BIIII)V", (void *)ui_java_typed},
                {"plain", "([B)V", (void *)ui_java_plain},
                {"key", "(I)V", (void *)ui_java_key},
                {"insets", "()V", (void *)ui_java_insets},
                {"menuGone", "(I)V", (void *)ui_java_menu_gone},
            };
            int bound = (*env)->RegisterNatives(env, cls, natives, 5) == 0;
            ui_input_state = (*env)->GetStaticMethodID(env, cls, "state", "([BIIIIII)V");
            ui_input_show = ui_input_state ? (*env)->GetStaticMethodID(env, cls, "show", "()V") : NULL;
            ui_input_copy = ui_input_show ? (*env)->GetStaticMethodID(env, cls, "copy", "([B)V") : NULL;
            ui_input_paste = ui_input_copy ? (*env)->GetStaticMethodID(env, cls, "paste", "()[B") : NULL;
            ui_input_menu = ui_input_paste ? (*env)->GetStaticMethodID(env, cls, "menu", "(IIIIII)V") : NULL;
            ui_input_no_menu = ui_input_menu ? (*env)->GetStaticMethodID(env, cls, "noMenu", "()V") : NULL;
            jclass spoken = bound && ui_input_no_menu ? (*env)->CallObjectMethod(env, loader, load, (*env)->NewStringUTF(env, "dev.uni.ui.UniSpoken")) : NULL;
            JNINativeMethod told[] = {{"listens", "(Z)V", (void *)ui_java_listens}, {"asked", "(II)V", (void *)ui_java_asked}};
            bound = spoken && !(*env)->ExceptionCheck(env) && (*env)->RegisterNatives(env, spoken, told, 2) == 0;
            ui_spoken_row = bound ? (*env)->GetStaticMethodID(env, spoken, "row", "([B)V") : NULL;
            ui_spoken_hover = ui_spoken_row ? (*env)->GetStaticMethodID(env, spoken, "hover", "(FFZ)V") : NULL;
            if (ui_spoken_hover) ui_spoken = (*env)->NewGlobalRef(env, spoken);
            if (!ui_spoken) ui_input_failed(env, "its class lacks a method");
            else ui_input = (*env)->NewGlobalRef(env, cls);
        }
    }
    if (ui_input) {
        jmethodID make = (*env)->GetStaticMethodID(env, ui_input, "make", "(Landroid/app/Activity;)V");
        if (make) (*env)->CallStaticVoidMethod(env, ui_input, make, activity->clazz);
        if (!make || (*env)->ExceptionCheck(env)) ui_input_failed(env, "its view was not made");
    }
    (*env)->PopLocalFrame(env, NULL);
}

/* Java, on the program's thread: attached once, for as long as the thread lives. */
static JNIEnv *ui_java(void) {
    static __thread JNIEnv *env;
    if (!env && ui_vm && ui_input) {
        JNIEnv *got = NULL;
        if ((*ui_vm)->AttachCurrentThreadAsDaemon(ui_vm, &got, NULL) == JNI_OK) env = got;
    }
    return env;
}

/* A new byte array with these bytes, or null. */
static jbyteArray ui_array(JNIEnv *env, const uint8_t *from, int64_t len) {
    jbyteArray out = (*env)->NewByteArray(env, (jsize)len);
    if (out && len > 0) (*env)->SetByteArrayRegion(env, out, 0, (jsize)len, (const jbyte *)from);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        return NULL;
    }
    return out;
}

/* The activity was made (android_app.c, before the program starts): its calls come here. */
void uni_android_ui_created(ANativeActivity *activity) {
    pthread_mutex_lock(&ui_lock);
    ui_activity = activity;
    ui_window = NULL;
    pthread_mutex_unlock(&ui_lock);
    ui_bars_dark = -1;
    activity->callbacks->onNativeWindowCreated = ui_window_created;
    activity->callbacks->onNativeWindowDestroyed = ui_window_destroyed;
    activity->callbacks->onNativeWindowResized = ui_window_resized;
    activity->callbacks->onNativeWindowRedrawNeeded = ui_window_redraw;
    activity->callbacks->onContentRectChanged = ui_content_rect;
    activity->callbacks->onConfigurationChanged = ui_configuration;
    activity->callbacks->onWindowFocusChanged = ui_focus;
    activity->callbacks->onStart = ui_started;
    activity->callbacks->onStop = ui_stopped;
    ui_input_made(activity);
    ui_read(activity);
}

/* The activity is gone: it is asked for nothing more. */
void uni_android_ui_destroyed(ANativeActivity *activity) {
    pthread_mutex_lock(&ui_lock);
    if (ui_activity == activity) ui_activity = NULL;
    pthread_mutex_unlock(&ui_lock);
}

/* ---- Touch and keys. */

static int ui_touch(ANativeActivity *activity, const AInputEvent *event) {
    int32_t action = AMotionEvent_getAction(event);
    int32_t hover = action & AMOTION_EVENT_ACTION_MASK;
    if (hover == AMOTION_EVENT_ACTION_HOVER_ENTER || hover == AMOTION_EVENT_ACTION_HOVER_MOVE || hover == AMOTION_EVENT_ACTION_HOVER_EXIT) {
        /* A finger that TalkBack lets explore the screen: it hears what is under it. */
        JNIEnv *env = activity->env;
        if (!ui_spoken) return 0;
        (*env)->CallStaticVoidMethod(env, ui_spoken, ui_spoken_hover, (jfloat)AMotionEvent_getX(event, 0), (jfloat)AMotionEvent_getY(event, 0), (jboolean)(hover == AMOTION_EVENT_ACTION_HOVER_EXIT));
        if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
        return 1;
    }
    size_t which = (size_t)((action & AMOTION_EVENT_ACTION_POINTER_INDEX_MASK) >> AMOTION_EVENT_ACTION_POINTER_INDEX_SHIFT);
    int kind = 0;
    size_t from = 0, to = 0;
    switch (action & AMOTION_EVENT_ACTION_MASK) {
    case AMOTION_EVENT_ACTION_DOWN:
    case AMOTION_EVENT_ACTION_POINTER_DOWN: kind = EV_DOWN; from = which; to = which + 1; break;
    case AMOTION_EVENT_ACTION_UP:
    case AMOTION_EVENT_ACTION_POINTER_UP: kind = EV_UP; from = which; to = which + 1; break;
    case AMOTION_EVENT_ACTION_MOVE: kind = EV_MOVE; to = AMotionEvent_getPointerCount(event); break;
    case AMOTION_EVENT_ACTION_CANCEL: ui_push((ui_event){.kind = EV_CANCEL}); return 1;
    default: return 0;
    }
    pthread_mutex_lock(&ui_lock);
    for (size_t i = from; i < to; i++) {
        ui_push_locked((ui_event){.kind = kind, .id = AMotionEvent_getPointerId(event, i), .a = AMotionEvent_getX(event, i), .b = AMotionEvent_getY(event, i)});
    }
    pthread_mutex_unlock(&ui_lock);
    return 1;
}

/* The character a key types with these modifiers, or 0: Android's own map of its keyboard. */
static int ui_character(ANativeActivity *activity, const AInputEvent *event) {
    JNIEnv *env = activity->env;
    int c = 0;
    if ((*env)->PushLocalFrame(env, 8) != 0) {
        (*env)->ExceptionClear(env);
        return 0;
    }
    jclass cls = (*env)->FindClass(env, "android/view/KeyCharacterMap");
    jmethodID load = cls ? (*env)->GetStaticMethodID(env, cls, "load", "(I)Landroid/view/KeyCharacterMap;") : NULL;
    jmethodID get = cls ? (*env)->GetMethodID(env, cls, "get", "(II)I") : NULL;
    jobject map = load && get ? (*env)->CallStaticObjectMethod(env, cls, load, (jint)AInputEvent_getDeviceId(event)) : NULL;
    if (map && !(*env)->ExceptionCheck(env)) c = (*env)->CallIntMethod(env, map, get, (jint)AKeyEvent_getKeyCode(event), (jint)AKeyEvent_getMetaState(event));
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        c = 0;
    }
    (*env)->PopLocalFrame(env, NULL);
    /* An accent that waits for the letter after it is not a character yet. */
    return c < 0 ? 0 : c;
}

/* The window's input, on the main thread: whether the program takes it. Volume, power and the
 * like stay Android's. */
int uni_android_ui_input(ANativeActivity *activity, const AInputEvent *event) {
    pthread_mutex_lock(&ui_lock);
    int open = ui_open;
    pthread_mutex_unlock(&ui_lock);
    if (!open) return 0;
    if (AInputEvent_getType(event) == AINPUT_EVENT_TYPE_MOTION) {
        return (AInputEvent_getSource(event) & AINPUT_SOURCE_CLASS_POINTER) ? ui_touch(activity, event) : 0;
    }
    if (AInputEvent_getType(event) != AINPUT_EVENT_TYPE_KEY) return 0;
    int32_t code = AKeyEvent_getKeyCode(event), action = AKeyEvent_getAction(event);
    if (code == AKEYCODE_BACK) {
        if (action == AKEY_EVENT_ACTION_UP && !(AKeyEvent_getFlags(event) & AKEY_EVENT_FLAG_CANCELED)) ui_push((ui_event){.kind = EV_BACK});
        return 1;
    }
    int c = ui_character(activity, event);
    /* With Ctrl or Meta held a letter or a digit is no character of Android's: a shortcut. */
    int shortcut = (AKeyEvent_getMetaState(event) & (AMETA_CTRL_ON | AMETA_META_ON)) && ((code >= AKEYCODE_A && code <= AKEYCODE_Z) || (code >= AKEYCODE_0 && code <= AKEYCODE_9));
    int ours = c > 0 || shortcut || code == AKEYCODE_DEL || code == AKEYCODE_FORWARD_DEL || code == AKEYCODE_ENTER || code == AKEYCODE_NUMPAD_ENTER || code == AKEYCODE_TAB ||
               code == AKEYCODE_ESCAPE || (code >= AKEYCODE_DPAD_UP && code <= AKEYCODE_DPAD_CENTER) || code == AKEYCODE_MOVE_HOME || code == AKEYCODE_MOVE_END ||
               code == AKEYCODE_PAGE_UP || code == AKEYCODE_PAGE_DOWN || code == AKEYCODE_CUT || code == AKEYCODE_COPY || code == AKEYCODE_PASTE;
    if (!ours) return 0;
    if (action == AKEY_EVENT_ACTION_DOWN) ui_push((ui_event){.kind = EV_KEY, .id = code, .a = AKeyEvent_getMetaState(event), .b = c});
    return 1;
}

/* ---- The program's side. */

static int ui_refresh;          /* the display's next refresh is asked for */
static int64_t ui_refresh_ns;   /* when the last one came, until `uni_android_ui_wait` gives it */

static void ui_refreshed(int64_t at, void *data) {
    (void)data;
    ui_refresh = 0;
    ui_refresh_ns = at;
}

enum { ID_LOOP = 1, ID_EVENTS = 2 };

/* The calling thread runs a window from now on, whose async loop wakes by `loop_fd`. 0, or -1
 * when this is not an app. */
int32_t uni_android_ui_open(int32_t loop_fd) {
    ALooper *looper = ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
    pthread_mutex_lock(&ui_lock);
    if (ui_wake < 0) ui_wake = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    int failed = !looper || ui_wake < 0;
    if (!failed) {
        ALooper_addFd(looper, ui_wake, ID_EVENTS, ALOOPER_EVENT_INPUT, NULL, NULL);
        ALooper_addFd(looper, loop_fd, ID_LOOP, ALOOPER_EVENT_INPUT, NULL, NULL);
        ui_open = 1;
        /* What the activity said before the program was ready to hear it. */
        if (ui_window) ui_push_locked((ui_event){.kind = EV_WINDOW});
    }
    pthread_mutex_unlock(&ui_lock);
    return failed ? -1 : 0;
}

/* Waits for something to do: at most `ms` milliseconds, or as long as it takes when negative;
 * with `refresh`, until the display's next refresh, whose time in nanoseconds of the system's
 * steady clock is then in `*refresh_ns` (0 when there was none). */
void uni_android_ui_wait(int64_t ms, int32_t refresh, int64_t *refresh_ns) {
    if (refresh && !ui_refresh) {
        AChoreographer *c = AChoreographer_getInstance();
        if (c) {
            ui_refresh = 1;
            AChoreographer_postFrameCallback64(c, ui_refreshed, NULL);
        }
    }
    ui_refresh_ns = 0;
    int timeout = ms < 0 ? -1 : ms > 3600000 ? 3600000 : (int)ms;
    /* Once: a descriptor that is ready stays so until it is read, which the program does next. */
    ALooper_pollOnce(timeout, NULL, NULL, NULL);
    *refresh_ns = ui_refresh_ns;
}

/* The steady clock the refreshes are told in, in nanoseconds. */
int64_t uni_android_ui_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static char *ui_taken; /* the text of the event taken last; the program's thread's */

/* Takes the next event into `out`: its kind, id, the three numbers and how long its text is;
 * 0 when there is none. */
int32_t uni_android_ui_next(double *out) {
    pthread_mutex_lock(&ui_lock);
    int have = ui_have > 0;
    if (have) {
        ui_event e = ui_events[ui_at];
        ui_at = (ui_at + 1) % ui_cap;
        ui_have--;
        out[0] = e.kind;
        out[1] = e.id;
        out[2] = e.a;
        out[3] = e.b;
        out[4] = e.c;
        out[5] = (double)e.len;
        free(ui_taken);
        ui_taken = e.text;
    } else {
        uint64_t n;
        (void)!read(ui_wake, &n, sizeof n);
    }
    pthread_mutex_unlock(&ui_lock);
    return have;
}

/* The text of the event taken last, until the next is. */
const void *uni_android_ui_text(void) { return ui_taken; }

/* Asks the display for its fastest refresh for this window (Android 11 and later: without it a
 * screen that can go faster stays at 60). */
static void ui_fastest(ANativeWindow *window) {
    typedef int32_t (*set_rate)(ANativeWindow *, float, int8_t);
    static set_rate set;
    static int looked;
    if (!looked) {
        looked = 1;
        set = (set_rate)dlsym(RTLD_DEFAULT, "ANativeWindow_setFrameRate");
    }
    if (set) set(window, 120.0f, 0);
}

/* The window to draw in from now on, or null: the program has let go of the one before, and of
 * everything made with it. */
void *uni_android_ui_window(void) {
    pthread_mutex_lock(&ui_lock);
    if (ui_held != ui_window) {
        if (ui_held) ANativeWindow_release(ui_held);
        ui_held = ui_window;
        if (ui_held) {
            ANativeWindow_acquire(ui_held);
            ui_fastest(ui_held);
        }
    }
    pthread_cond_broadcast(&ui_cond);
    ANativeWindow *held = ui_held;
    pthread_mutex_unlock(&ui_lock);
    return held;
}

/* The redraw numbered `id` is done. */
void uni_android_ui_drawn(int32_t id) {
    pthread_mutex_lock(&ui_lock);
    if (id > ui_drawn) ui_drawn = id;
    pthread_cond_broadcast(&ui_cond);
    pthread_mutex_unlock(&ui_lock);
}

/* The window's size, density, edges and the rest, as `ST_WIDTH` and on number them. */
void uni_android_ui_state(double *out) {
    pthread_mutex_lock(&ui_lock);
    memcpy(out, ui_state, sizeof ui_state);
    pthread_mutex_unlock(&ui_lock);
}

/* The focused field as the on-screen keyboard is to see it (UniInput.state): `len` bytes of
 * text, those from `from` to `to` selected, its kind (0 for no field, and no keyboard), what
 * Enter does, the keyboard's last edit it has taken, and its number. */
void uni_android_ui_field(const uint8_t *text, int64_t len, int64_t from, int64_t to, int32_t kind, int32_t enter, int32_t after, int32_t field) {
    JNIEnv *env = ui_java();
    jbyteArray a = env ? ui_array(env, text, len) : NULL;
    if (!a) return;
    (*env)->CallStaticVoidMethod(env, ui_input, ui_input_state, a, (jint)from, (jint)to, (jint)kind, (jint)enter, (jint)after, (jint)field);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, a);
}

/* Shows the on-screen keyboard again for the focused field, as a tap in it asks. */
void uni_android_ui_show(void) {
    JNIEnv *env = ui_java();
    if (!env) return;
    (*env)->CallStaticVoidMethod(env, ui_input, ui_input_show);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
}

/* Shows Android's toolbar for editing by a place of the window's, in its pixels, for the time
 * `asked`: `can` has a bit for each of cut, copy, paste and select all. */
void uni_android_ui_menu(int32_t left, int32_t top, int32_t right, int32_t bottom, int32_t can, int32_t asked) {
    JNIEnv *env = ui_java();
    if (!env) return;
    (*env)->CallStaticVoidMethod(env, ui_input, ui_input_menu, (jint)left, (jint)top, (jint)right, (jint)bottom, (jint)can, (jint)asked);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
}

void uni_android_ui_no_menu(void) {
    JNIEnv *env = ui_java();
    if (!env) return;
    (*env)->CallStaticVoidMethod(env, ui_input, ui_input_no_menu);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
}

/* Gives the clipboard `len` bytes of text. */
void uni_android_ui_copy(const uint8_t *text, int64_t len) {
    JNIEnv *env = ui_java();
    jbyteArray a = env ? ui_array(env, text, len) : NULL;
    if (!a) return;
    (*env)->CallStaticVoidMethod(env, ui_input, ui_input_copy, a);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, a);
}

/* The clipboard's text, its length in `len`: freed by the next call. Null when it has none. */
const void *uni_android_ui_paste(int64_t *len) {
    static char *last;
    free(last);
    last = NULL;
    *len = 0;
    JNIEnv *env = ui_java();
    if (!env) return NULL;
    jbyteArray a = (*env)->CallStaticObjectMethod(env, ui_input, ui_input_paste);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        return NULL;
    }
    if (!a) return NULL;
    last = ui_bytes(env, a, len);
    (*env)->DeleteLocalRef(env, a);
    return last;
}

/* The system's font for character `c` near a weight and slant, of its sans-serif or its
 * monospace: its file's path into `path` (of `cap` bytes), its number in a file of several into
 * `index`, and its design axes into `tags` and `values` (at most 8). How many axes, or -1 when
 * there is no such font. */
int32_t uni_android_ui_font(uint32_t c, int32_t weight, int32_t italic, int32_t mono, char *path, int64_t cap, int32_t *index, uint32_t *tags, double *values) {
    uint16_t text[2] = {(uint16_t)c, 0};
    uint32_t len = 1, run = 0;
    if (c >= 0x10000) {
        text[0] = (uint16_t)(0xD800 + ((c - 0x10000) >> 10));
        text[1] = (uint16_t)(0xDC00 + ((c - 0x10000) & 0x3FF));
        len = 2;
    }
    AFontMatcher *m = AFontMatcher_create();
    AFontMatcher_setStyle(m, (uint16_t)weight, italic != 0);
    AFont *font = AFontMatcher_match(m, mono ? "monospace" : "sans-serif", text, len, &run);
    AFontMatcher_destroy(m);
    if (!font) return -1;
    const char *file = AFont_getFontFilePath(font);
    int32_t axes = -1;
    if (file && (int64_t)strlen(file) < cap) {
        strcpy(path, file);
        *index = (int32_t)AFont_getCollectionIndex(font);
        axes = (int32_t)AFont_getAxisCount(font);
        if (axes > 8) axes = 8;
        for (int32_t i = 0; i < axes; i++) {
            tags[i] = AFont_getAxisTag(font, (uint32_t)i);
            values[i] = AFont_getAxisValue(font, (uint32_t)i);
        }
    }
    AFont_close(font);
    return axes;
}

/* What TalkBack reads, whole (UniSpoken.row). */
void uni_android_ui_spoken(const uint8_t *row, int64_t len) {
    JNIEnv *env = ui_java();
    jbyteArray a = env ? ui_array(env, row, len) : NULL;
    if (!a) return;
    (*env)->CallStaticVoidMethod(env, ui_spoken, ui_spoken_row, a);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, a);
}

/* Leaves the app, as Back does when nothing in it takes it. */
void uni_android_ui_finish(void) {
    pthread_mutex_lock(&ui_lock);
    if (ui_activity) ANativeActivity_finish(ui_activity);
    pthread_mutex_unlock(&ui_lock);
}

#else

int32_t uni_android_ui_open(int32_t loop_fd) {
    (void)loop_fd;
    return -1;
}

void uni_android_ui_wait(int64_t ms, int32_t refresh, int64_t *refresh_ns) { (void)ms, (void)refresh, *refresh_ns = 0; }

int64_t uni_android_ui_now(void) { return 0; }

int32_t uni_android_ui_next(double *out) {
    (void)out;
    return 0;
}

void *uni_android_ui_window(void) { return 0; }

void uni_android_ui_drawn(int32_t id) { (void)id; }

void uni_android_ui_state(double *out) {
    for (int i = 0; i < ST_COUNT; i++) out[i] = 0;
}

void uni_android_ui_field(const uint8_t *text, int64_t len, int64_t from, int64_t to, int32_t kind, int32_t enter, int32_t after, int32_t field) {
    (void)text, (void)len, (void)from, (void)to, (void)kind, (void)enter, (void)after, (void)field;
}

void uni_android_ui_show(void) {}

void uni_android_ui_menu(int32_t left, int32_t top, int32_t right, int32_t bottom, int32_t can, int32_t asked) {
    (void)left, (void)top, (void)right, (void)bottom, (void)can, (void)asked;
}

void uni_android_ui_no_menu(void) {}

void uni_android_ui_spoken(const uint8_t *row, int64_t len) { (void)row, (void)len; }

const void *uni_android_ui_text(void) { return 0; }

void uni_android_ui_copy(const uint8_t *text, int64_t len) { (void)text, (void)len; }

const void *uni_android_ui_paste(int64_t *len) {
    *len = 0;
    return 0;
}

int32_t uni_android_ui_font(uint32_t c, int32_t weight, int32_t italic, int32_t mono, char *path, int64_t cap, int32_t *index, uint32_t *tags, double *values) {
    (void)c, (void)weight, (void)italic, (void)mono, (void)path, (void)cap, (void)index, (void)tags, (void)values;
    return -1;
}

void uni_android_ui_finish(void) {}

#endif
