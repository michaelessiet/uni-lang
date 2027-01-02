package dev.example.notes;

import android.app.Activity;

/** What the test `android_code` in compiler/tests/build.rs has an app call in Java. */
public final class Hello {
    static native String asked();

    static String word(Activity a) {
        return asked() + " from " + a.getPackageName();
    }
}
