package dev.uni.ui;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Rect;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.ActionMode;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import java.nio.charset.Charset;
import java.text.BreakIterator;

/**
 * What a `std ui` window on Android needs Java for: Android's keyboards talk only to a View
 * with an InputConnection, and the clipboard is a service of Java's. The window is drawn by the
 * program (compiler/std/native/ui_android.c, which loads this class from ui_android_dex.h, made
 * from this file by make_dex.sh); this view shows nothing.
 *
 * For a text field it holds the field's text as the keyboard sees it, in `text`. What the
 * keyboard does to it is told to the program, whole, with a number that counts up; what the
 * program makes of it, or does to the field itself, comes back by `state` with the number it had
 * last taken, and is left aside where the keyboard has done more since: the program answers that
 * too. What is being composed counts as typed, as in Android's own fields. A password, a code
 * editor or a terminal (`PLAIN`) takes what is typed as it comes, and the keyboard is asked not
 * to compose.
 */
public final class UniInput extends View {
    /* The kinds of field, as host.android.uni numbers them. */
    static final int NONE = 0, TEXT = 1, EMAIL = 2, NUMBER = 3, SEARCH = 4, PASSWORD = 5, CODE = 6;
    /* What Enter does: the next line, or what the field does on Enter, named on the key. */
    static final int LINE = 0, DONE = 1, SEND = 2;

    /* Android 7's keys for editing (`KeyEvent.KEYCODE_CUT` and on), and one that is no key of
     * Android's, to select everything. */
    static final int CUT = 277, COPY = 278, PASTE = 279, ALL = -1;

    static final Charset UTF8 = Charset.forName("UTF-8");
    static final Handler main = new Handler(Looper.getMainLooper());
    static UniInput it;

    /* Told to the program, on the main thread. */
    static native void typed(byte[] text, int from, int to, int serial, int field);
    static native void plain(byte[] text);
    static native void key(int code);
    static native void insets();
    static native void menuGone(int asked);

    final Activity activity;
    final InputMethodManager keyboards;
    final SpannableStringBuilder text = new SpannableStringBuilder();
    int field, kind = NONE, enter = LINE;
    int serial;
    /* The text and selection the program has, or is being told. */
    String toldText = "";
    int toldFrom, toldTo;

    UniInput(Activity activity) {
        super(activity);
        this.activity = activity;
        keyboards = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    /** Puts the view in the activity's window, in a corner, and listens for its edges. */
    static void make(Activity activity) {
        it = new UniInput(activity);
        activity.addContentView(it, new ViewGroup.LayoutParams(1, 1));
        UniSpoken.make(activity);
        activity.getWindow().getDecorView().setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            public WindowInsets onApplyWindowInsets(View v, WindowInsets in) {
                /* The window's own insets are these once this has returned. */
                main.post(new Runnable() {
                    public void run() {
                        insets();
                    }
                });
                return v.onApplyWindowInsets(in);
            }
        });
    }

    /* ---- From the program, on its thread. */

    /** The focused field as the program has it, its number (another for each field that gets the
     * focus) and its kind, NONE for none, from byte `from` to byte
     * `to` of `utf8` selected, after it took the keyboard's edit `after`. */
    static void state(final byte[] utf8, final int from, final int to, final int kind, final int enter, final int after, final int field) {
        main.post(new Runnable() {
            public void run() {
                if (it != null) it.take(new String(utf8, UTF8), units(utf8, from), units(utf8, to), kind, enter, after, field);
            }
        });
    }

    /** Shows the keyboard again for the field that has the focus. */
    static void show() {
        main.post(new Runnable() {
            public void run() {
                if (it != null && it.kind != NONE) it.up();
            }
        });
    }

    static void copy(final byte[] utf8) {
        main.post(new Runnable() {
            public void run() {
                if (it == null) return;
                ClipboardManager c = (ClipboardManager) it.activity.getSystemService(Context.CLIPBOARD_SERVICE);
                c.setPrimaryClip(ClipData.newPlainText("", new String(utf8, UTF8)));
            }
        });
    }

    /** The clipboard's text, or null: read on the main thread, which waits for nothing here. */
    static byte[] paste() throws InterruptedException {
        final byte[][] got = new byte[1][];
        final boolean[] done = new boolean[1];
        main.post(new Runnable() {
            public void run() {
                byte[] text = null;
                try {
                    if (it != null) {
                        ClipboardManager c = (ClipboardManager) it.activity.getSystemService(Context.CLIPBOARD_SERVICE);
                        ClipData d = c.getPrimaryClip();
                        if (d != null && d.getItemCount() > 0) {
                            CharSequence s = d.getItemAt(0).coerceToText(it.activity);
                            if (s != null) text = s.toString().getBytes(UTF8);
                        }
                    }
                } catch (RuntimeException e) {
                    text = null;
                }
                synchronized (done) {
                    got[0] = text;
                    done[0] = true;
                    done.notifyAll();
                }
            }
        });
        long until = System.currentTimeMillis() + 2000;
        synchronized (done) {
            while (!done[0]) {
                long left = until - System.currentTimeMillis();
                if (left <= 0) return null;
                done.wait(left);
            }
        }
        return got[0];
    }

    /* ---- The edit menu: Android's floating toolbar over the text that a finger is in. */

    /* What the menu can offer, as host.android.uni numbers them. */
    static final int CAN_CUT = 1, CAN_COPY = 2, CAN_PASTE = 4, CAN_ALL = 8;
    ActionMode bar;
    int barAsked;

    /** Shows it by a place of the window's, in pixels, for the time `asked`. */
    static void menu(final int left, final int top, final int right, final int bottom, final int can, final int asked) {
        main.post(new Runnable() {
            public void run() {
                if (it != null) it.bar(new Rect(left, top, right, bottom), can, asked);
            }
        });
    }

    static void noMenu() {
        main.post(new Runnable() {
            public void run() {
                if (it != null) it.noBar();
            }
        });
    }

    void noBar() {
        ActionMode was = bar;
        bar = null;
        if (was != null) was.finish();
    }

    void bar(final Rect at, int can, final int asked) {
        noBar();
        ClipboardManager c = (ClipboardManager) activity.getSystemService(Context.CLIPBOARD_SERVICE);
        final int[] ids = {android.R.id.cut, android.R.id.copy, android.R.id.paste, android.R.id.selectAll};
        final int[] names = {android.R.string.cut, android.R.string.copy, android.R.string.paste, android.R.string.selectAll};
        final int offered = c.hasPrimaryClip() ? can : can & ~CAN_PASTE;
        if (offered == 0) {
            menuGone(asked);
            return;
        }
        barAsked = asked;
        /* The view that fills the window: the toolbar keeps to the one it is asked of. */
        bar = ((View) getParent()).startActionMode(new ActionMode.Callback2() {
            @Override
            public boolean onCreateActionMode(ActionMode mode, Menu menu) {
                for (int i = 0; i < ids.length; i++) {
                    if ((offered & 1 << i) != 0) menu.add(Menu.NONE, ids[i], i, names[i]).setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS);
                }
                return true;
            }

            @Override
            public boolean onPrepareActionMode(ActionMode mode, Menu menu) {
                return false;
            }

            @Override
            public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
                return UniInput.menu(item.getItemId());
            }

            @Override
            public void onDestroyActionMode(ActionMode mode) {
                if (bar != mode) return;
                bar = null;
                menuGone(barAsked);
            }

            @Override
            public void onGetContentRect(ActionMode mode, View view, Rect out) {
                out.set(at);
            }
        }, ActionMode.TYPE_FLOATING);
        if (bar == null) menuGone(asked);
    }

    /** How large the person reads, 1 being the size a phone comes with, and whether what moves is to
     * keep still: no animation runs on the phone. */
    static float[] system(Activity a) {
        float moves = Settings.Global.getFloat(a.getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1);
        return new float[] {a.getResources().getConfiguration().fontScale, moves == 0 ? 1 : 0};
    }

    /** How many of Java's characters the first `bytes` of `utf8` are. */
    static int units(byte[] utf8, int bytes) {
        return new String(utf8, 0, Math.max(0, Math.min(bytes, utf8.length)), UTF8).length();
    }

    static int bytes(String s, int units) {
        return s.substring(0, Math.max(0, Math.min(units, s.length()))).getBytes(UTF8).length;
    }

    /* ---- The field, on the main thread. */

    boolean composes() {
        return kind != NONE && kind < PASSWORD;
    }

    void up() {
        if (!isFocused()) requestFocus();
        keyboards.showSoftInput(this, 0);
    }

    void take(String s, int from, int to, int kind, int enter, int after, int field) {
        boolean was = this.kind != NONE;
        boolean other = field != this.field, changed = other || kind != this.kind || enter != this.enter;
        if (!changed && after < serial) return;
        this.field = field;
        this.kind = kind;
        this.enter = enter;
        if (kind == NONE) {
            text.clear();
            if (was) {
                keyboards.hideSoftInputFromWindow(getWindowToken(), 0);
                keyboards.restartInput(this);
            }
            return;
        }
        boolean same = s.contentEquals(text);
        toldText = s;
        toldFrom = from;
        toldTo = to;
        if (!same) text.replace(0, text.length(), s);
        if (!same || from != Selection.getSelectionStart(text) || to != Selection.getSelectionEnd(text)) {
            BaseInputConnection.removeComposingSpans(text);
            Selection.setSelection(text, from, to);
            if (same && !changed) keyboards.updateSelection(this, from, to, -1, -1);
        }
        if (!same || changed) {
            if (!isFocused()) requestFocus();
            keyboards.restartInput(this);
        }
        if (!was || other) up();
    }

    /** The keyboard may have changed the text: the program is told when it did. */
    void edited() {
        String s = text.toString();
        int from = Math.max(0, Selection.getSelectionStart(text)), to = Math.max(0, Selection.getSelectionEnd(text));
        if (!s.equals(toldText) || from != toldFrom || to != toldTo) {
            toldText = s;
            toldFrom = from;
            toldTo = to;
            serial++;
            typed(s.getBytes(UTF8), bytes(s, from), bytes(s, to), serial, field);
        }
        keyboards.updateSelection(this, from, to, BaseInputConnection.getComposingSpanStart(text), BaseInputConnection.getComposingSpanEnd(text));
    }

    /** What a keyboard's own buttons for editing ask, as the keys that do it. */
    static boolean menu(int id) {
        switch (id) {
            case android.R.id.cut: key(CUT); return true;
            case android.R.id.copy: key(COPY); return true;
            case android.R.id.paste: key(PASTE); return true;
            case android.R.id.selectAll: key(ALL); return true;
            default: return false;
        }
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return kind != NONE;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        if (kind == NONE) return null;
        out.packageName = activity.getPackageName();
        out.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        switch (kind) {
            case EMAIL: out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS; break;
            case NUMBER: out.inputType = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL | InputType.TYPE_NUMBER_FLAG_SIGNED; break;
            case PASSWORD: out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD; break;
            case CODE: out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS; break;
            case SEARCH: out.inputType = InputType.TYPE_CLASS_TEXT; break;
            default: out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
        }
        if (enter == LINE) {
            if (kind != PASSWORD && kind != NUMBER) out.inputType |= InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            out.imeOptions |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        } else {
            out.imeOptions |= kind == SEARCH ? EditorInfo.IME_ACTION_SEARCH : enter == SEND ? EditorInfo.IME_ACTION_SEND : EditorInfo.IME_ACTION_DONE;
        }
        if (composes()) {
            out.initialSelStart = Selection.getSelectionStart(text);
            out.initialSelEnd = Selection.getSelectionEnd(text);
            out.initialCapsMode = android.text.TextUtils.getCapsMode(text, Math.max(0, out.initialSelStart), out.inputType);
            return new Typing();
        }
        return new Plain();
    }

    /** The keyboard on a text field: it edits `text`, which the program hears of after each
     * step, or after a batch of them. */
    final class Typing extends BaseInputConnection {
        int batch;

        Typing() {
            super(UniInput.this, true);
        }

        @Override
        public Editable getEditable() {
            return text;
        }

        @Override
        public boolean beginBatchEdit() {
            batch++;
            return true;
        }

        @Override
        public boolean endBatchEdit() {
            if (batch > 0) batch--;
            if (batch == 0) edited();
            return batch > 0;
        }

        boolean after(boolean r) {
            if (batch == 0) edited();
            return r;
        }

        @Override
        public boolean commitText(CharSequence s, int at) {
            return after(super.commitText(s, at));
        }

        @Override
        public boolean setComposingText(CharSequence s, int at) {
            return after(super.setComposingText(s, at));
        }

        @Override
        public boolean setComposingRegion(int from, int to) {
            return after(super.setComposingRegion(from, to));
        }

        @Override
        public boolean finishComposingText() {
            return after(super.finishComposingText());
        }

        @Override
        public boolean deleteSurroundingText(int before, int behind) {
            return after(super.deleteSurroundingText(before, behind));
        }

        @Override
        public boolean setSelection(int from, int to) {
            return after(super.setSelection(from, to));
        }

        @Override
        public boolean performContextMenuAction(int id) {
            return menu(id);
        }

        @Override
        public boolean performEditorAction(int action) {
            key(KeyEvent.KEYCODE_ENTER);
            return true;
        }

        /** Keyboards that press keys rather than edit: what they type goes in the text too, so
         * that it keeps its order with what is edited. */
        @Override
        public boolean sendKeyEvent(KeyEvent e) {
            int code = e.getKeyCode();
            if (e.getAction() == KeyEvent.ACTION_UP) return true;
            int from = Math.max(0, Selection.getSelectionStart(text)), to = Math.max(0, Selection.getSelectionEnd(text));
            if (code == KeyEvent.KEYCODE_DEL || code == KeyEvent.KEYCODE_FORWARD_DEL) {
                int a = Math.min(from, to), b = Math.max(from, to);
                if (a == b) {
                    BreakIterator i = BreakIterator.getCharacterInstance();
                    i.setText(text.toString());
                    if (code == KeyEvent.KEYCODE_DEL) a = a > 0 ? i.preceding(a) : 0;
                    else b = b < text.length() ? i.following(b) : b;
                }
                text.delete(a, b);
                return after(true);
            }
            if (code == KeyEvent.KEYCODE_ENTER && enter == LINE) return commitText("\n", 1);
            CharSequence s = e.getAction() == KeyEvent.ACTION_MULTIPLE && code == KeyEvent.KEYCODE_UNKNOWN ? e.getCharacters() : null;
            int c = e.getUnicodeChar();
            if (s == null && c > 31 && (e.getMetaState() & (KeyEvent.META_CTRL_ON | KeyEvent.META_META_ON)) == 0) s = new String(Character.toChars(c));
            if (s != null) return commitText(s, 1);
            key(code);
            return true;
        }
    }

    /** The keyboard where text is taken as it is typed. What it composes all the same is typed at
     * once, and typed again when it changes. */
    final class Plain extends BaseInputConnection {
        String composing = "";

        Plain() {
            super(UniInput.this, false);
        }

        void type(String s, String last) {
            int same = 0;
            while (same < s.length() && same < last.length() && s.charAt(same) == last.charAt(same)) same++;
            if (same > 0 && same < last.length() && Character.isLowSurrogate(last.charAt(same))) same--;
            for (int i = last.codePointCount(same, last.length()); i > 0; i--) key(KeyEvent.KEYCODE_DEL);
            if (same < s.length()) plain(s.substring(same).getBytes(UTF8));
        }

        @Override
        public boolean commitText(CharSequence s, int at) {
            type(s.toString(), composing);
            composing = "";
            return true;
        }

        @Override
        public boolean setComposingText(CharSequence s, int at) {
            type(s.toString(), composing);
            composing = s.toString();
            return true;
        }

        @Override
        public boolean finishComposingText() {
            composing = "";
            return true;
        }

        @Override
        public boolean deleteSurroundingText(int before, int behind) {
            for (int i = 0; i < before; i++) key(KeyEvent.KEYCODE_DEL);
            for (int i = 0; i < behind; i++) key(KeyEvent.KEYCODE_FORWARD_DEL);
            return true;
        }

        @Override
        public boolean performContextMenuAction(int id) {
            return menu(id);
        }

        @Override
        public boolean performEditorAction(int action) {
            key(KeyEvent.KEYCODE_ENTER);
            return true;
        }

        @Override
        public boolean sendKeyEvent(KeyEvent e) {
            if (e.getAction() == KeyEvent.ACTION_UP) return true;
            CharSequence s = e.getAction() == KeyEvent.ACTION_MULTIPLE ? e.getCharacters() : null;
            int c = e.getUnicodeChar();
            if (s == null && c > 31 && (e.getMetaState() & (KeyEvent.META_CTRL_ON | KeyEvent.META_META_ON)) == 0) s = new String(Character.toChars(c));
            if (s != null) return commitText(s, 1);
            key(e.getKeyCode());
            return true;
        }
    }
}
