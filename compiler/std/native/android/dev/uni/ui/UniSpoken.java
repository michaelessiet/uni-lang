package dev.uni.ui;

import android.app.Activity;
import android.content.Context;
import android.graphics.Rect;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import java.nio.charset.Charset;
import java.util.ArrayList;
import java.util.List;

/**
 * What TalkBack reads of a `std ui` window on Android, and what it asks of it: a view over the
 * whole window that shows nothing and holds a row of elements, as the program has them
 * (compiler/std/ui/spoken.uni). The program sends the row, whole, when something in it changed
 * and somebody listens; each element has a number that stays its own. Touches never come to this
 * view, as the window's input is the program's, but the finger that explores the screen is told
 * to it (`hover`).
 */
final class UniSpoken extends View {
    /* What an element is, as host.android.uni numbers them: each a class of Android's, by which
     * TalkBack says what it is. */
    static final String[] CLASSES = {
        "android.widget.TextView", "android.widget.Button", "android.widget.EditText", "android.widget.EditText", "android.widget.CheckBox",
        "android.widget.RadioButton", "android.widget.Switch", "android.widget.SeekBar", "android.widget.ImageView", "android.widget.TextView",
        "android.widget.TextView", "android.widget.Button", "android.view.MenuItem", "android.widget.Spinner", "android.widget.ProgressBar",
    };
    static final int FIELD = 2, AREA = 3, HEADING = 9;

    /* What it is like and can do. */
    static final int PRESS = 1, FOCUS = 2, MORE = 4, LESS = 8, CHECKS = 16, CHECKED = 32, SELECTED = 64, DISABLED = 128, SECURE = 256, BEYOND = 512, FOCUSED = 1024;

    /* What is asked of one. */
    static final int DO_PRESS = 0, DO_MORE = 1, DO_LESS = 2, DO_LOOK = 3;

    static final Charset UTF8 = Charset.forName("UTF-8");
    static UniSpoken it;

    /* Told to the program, on the main thread. */
    static native void listens(boolean on);
    static native void asked(int id, int what);

    static final class Element {
        int id, role, is;
        Rect at;
        String label, value, hint;

        boolean is(int what) {
            return (is & what) != 0;
        }

        boolean field() {
            return role == FIELD || role == AREA;
        }
    }

    final AccessibilityManager manager;
    List<Element> row = new ArrayList<Element>();
    /* What is over everything else, as a dialog, or empty. */
    String top = "";
    /* The elements TalkBack is at, and the finger. */
    int at = -1, under = -1;

    UniSpoken(Activity activity) {
        super(activity);
        manager = (AccessibilityManager) activity.getSystemService(Context.ACCESSIBILITY_SERVICE);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
    }

    static void make(Activity activity) {
        final UniSpoken view = new UniSpoken(activity);
        it = view;
        activity.addContentView(view, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        view.manager.addAccessibilityStateChangeListener(new AccessibilityManager.AccessibilityStateChangeListener() {
            public void onAccessibilityStateChanged(boolean on) {
                if (it == view) listens(on);
                else view.manager.removeAccessibilityStateChangeListener(this);
            }
        });
        listens(view.manager.isEnabled());
    }

    /** The row as the program has it: what is on top, then the elements, each ended by 30, with 31
     * between its parts. From any thread. */
    static void row(final byte[] utf8) {
        UniInput.main.post(new Runnable() {
            public void run() {
                if (it != null) it.take(new String(utf8, UTF8));
            }
        });
    }

    /** A finger that explores the screen, in the window's pixels; gone when it is lifted. */
    static void hover(float x, float y, boolean gone) {
        if (it != null) it.over((int) x, (int) y, gone);
    }

    void take(String s) {
        List<Element> now = new ArrayList<Element>();
        String[] parts = s.split("\u001e", -1);
        for (int i = 1; i < parts.length - 1; i++) {
            String[] f = parts[i].split("\u001f", -1);
            Element e = new Element();
            e.id = Integer.parseInt(f[0]);
            e.role = Integer.parseInt(f[1]);
            e.is = Integer.parseInt(f[2]);
            e.at = new Rect(Integer.parseInt(f[3]), Integer.parseInt(f[4]), Integer.parseInt(f[5]), Integer.parseInt(f[6]));
            e.label = f[7];
            e.value = f[8];
            e.hint = f[9];
            now.add(e);
        }
        Element was = focused();
        row = now;
        if (at >= 0 && find(at) == null) at = -1;
        if (under >= 0 && find(under) == null) under = -1;
        tell(-1, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED, null);
        if (!parts[0].equals(top)) {
            top = parts[0];
            /* A dialog came, or went: TalkBack says its name and starts there. */
            String name = top.substring(top.indexOf('\u001f') + 1);
            tell(-1, AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED, name);
        }
        Element is = focused();
        if (is == null) return;
        if (was == null || was.id != is.id) tell(is.id, AccessibilityEvent.TYPE_VIEW_FOCUSED, null);
        else if (is.field() && !is.value.equals(was.value)) typed(is, was.value);
    }

    /** What was typed in the field, or deleted, which TalkBack repeats. */
    void typed(Element e, String before) {
        String now = e.value;
        int from = 0, end = 0;
        while (from < now.length() && from < before.length() && now.charAt(from) == before.charAt(from)) from++;
        while (end < now.length() - from && end < before.length() - from && now.charAt(now.length() - 1 - end) == before.charAt(before.length() - 1 - end)) end++;
        if (!manager.isEnabled()) return;
        AccessibilityEvent a = event(e.id, AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED);
        a.setFromIndex(from);
        a.setAddedCount(now.length() - from - end);
        a.setRemovedCount(before.length() - from - end);
        a.setBeforeText(before);
        a.getText().add(now);
        send(a);
    }

    Element find(int id) {
        for (Element e : row) if (e.id == id) return e;
        return null;
    }

    Element focused() {
        for (Element e : row) if (e.is(FOCUSED)) return e;
        return null;
    }

    void over(int x, int y, boolean gone) {
        Element found = null;
        if (!gone) {
            for (Element e : row) {
                /* The smallest where two lie over each other. */
                if (!e.is(BEYOND) && e.at.contains(x, y) && (found == null || e.at.width() * e.at.height() <= found.at.width() * found.at.height())) found = e;
            }
        }
        int id = found == null ? -1 : found.id;
        if (id == under) return;
        int was = under;
        under = id;
        if (id >= 0) tell(id, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER, null);
        if (was >= 0) tell(was, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, null);
    }

    /* ---- What is told to TalkBack. */

    AccessibilityEvent event(int id, int type) {
        AccessibilityEvent a = AccessibilityEvent.obtain(type);
        a.setPackageName(getContext().getPackageName());
        Element e = id < 0 ? null : find(id);
        a.setClassName(e == null ? "android.view.View" : CLASSES[e.role]);
        a.setEnabled(e == null || !e.is(DISABLED));
        if (e != null) {
            a.setPassword(e.is(SECURE));
            a.setChecked(e.is(CHECKED));
            a.setSource(this, id);
        } else {
            a.setSource(this);
        }
        return a;
    }

    void tell(int id, int type, String words) {
        if (!manager.isEnabled()) return;
        AccessibilityEvent a = event(id, type);
        if (type == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) a.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE);
        if (words != null) a.getText().add(words);
        send(a);
    }

    void send(AccessibilityEvent a) {
        if (getParent() != null) getParent().requestSendAccessibilityEvent(this, a);
    }

    /* ---- What TalkBack asks. */

    /** A method newer than the classes this is compiled against. */
    static void set(AccessibilityNodeInfo n, String name, Class<?> type, Object to) {
        try {
            AccessibilityNodeInfo.class.getMethod(name, type).invoke(n, to);
        } catch (ReflectiveOperationException e) {
            /* An Android without it says less. */
        }
    }

    final AccessibilityNodeProvider provider = new AccessibilityNodeProvider() {
        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
            if (id == HOST_VIEW_ID) {
                AccessibilityNodeInfo n = AccessibilityNodeInfo.obtain(UniSpoken.this);
                onInitializeAccessibilityNodeInfo(n);
                for (Element e : row) n.addChild(UniSpoken.this, e.id);
                return n;
            }
            Element e = find(id);
            return e == null ? null : node(e);
        }

        @Override
        public boolean performAction(int id, int action, Bundle arguments) {
            if (id == HOST_VIEW_ID) return performAccessibilityAction(action, arguments);
            Element e = find(id);
            return e != null && perform(e, action);
        }

        @Override
        public AccessibilityNodeInfo findFocus(int focus) {
            Element e = focus == AccessibilityNodeInfo.FOCUS_ACCESSIBILITY ? find(at) : focused();
            return e == null ? null : node(e);
        }
    };

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        return provider;
    }

    AccessibilityNodeInfo node(Element e) {
        AccessibilityNodeInfo n = AccessibilityNodeInfo.obtain(this, e.id);
        n.setParent(this);
        n.setPackageName(getContext().getPackageName());
        n.setClassName(CLASSES[e.role]);
        Rect r = new Rect(e.at);
        if (e.is(BEYOND)) {
            /* Scrolled out of sight, at the edge it is past: TalkBack passes over what is too thin
             * to be seen, and brings this into sight when it comes to it. */
            int thick = (int) (24 * getResources().getDisplayMetrics().density);
            if (r.top + thick > getRootView().getHeight()) r.top = Math.max(0, r.bottom - thick);
            else r.bottom = r.top + thick;
        }
        int[] on = new int[2], in = new int[2];
        getLocationOnScreen(on);
        getLocationInWindow(in);
        Rect inside = new Rect(r);
        inside.offset(-in[0], -in[1]);
        n.setBoundsInParent(inside);
        r.offset(on[0] - in[0], on[1] - in[1]);
        n.setBoundsInScreen(r);
        n.setVisibleToUser(true);
        boolean on_ = !e.is(DISABLED);
        n.setEnabled(on_);
        n.setSelected(e.is(SELECTED));
        n.setCheckable(e.is(CHECKS));
        n.setChecked(e.is(CHECKED));
        n.setPassword(e.is(SECURE));
        n.setFocusable(e.is(FOCUS));
        n.setFocused(e.is(FOCUSED));
        if (e.field()) {
            /* What is in it, or what belongs there; its name either way. */
            n.setEditable(on_);
            n.setMultiLine(e.role == AREA);
            n.setText(e.value);
            set(n, "setHintText", CharSequence.class, e.hint.isEmpty() || e.hint.equals(e.label) ? e.label : e.label.isEmpty() ? e.hint : e.label + ", " + e.hint);
            set(n, "setShowingHintText", boolean.class, false);
        } else {
            n.setText(e.value.isEmpty() ? e.label : e.label.isEmpty() ? e.value : e.label + ", " + e.value);
        }
        if (e.role == HEADING) set(n, "setHeading", boolean.class, true);
        boolean press = on_ && e.is(PRESS | FOCUS);
        n.setClickable(press);
        if (press) n.addAction(AccessibilityNodeInfo.ACTION_CLICK);
        if (on_ && e.is(MORE)) n.addAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
        if (on_ && e.is(LESS)) n.addAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD);
        n.setAccessibilityFocused(e.id == at);
        n.addAction(e.id == at ? AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS : AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
        return n;
    }

    boolean perform(Element e, int action) {
        boolean on = !e.is(DISABLED);
        switch (action) {
            case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS:
                if (at == e.id) return false;
                at = e.id;
                tell(at, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED, null);
                asked(e.id, DO_LOOK);
                return true;
            case AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS:
                if (at != e.id) return false;
                at = -1;
                tell(e.id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, null);
                return true;
            case AccessibilityNodeInfo.ACTION_CLICK:
            case AccessibilityNodeInfo.ACTION_FOCUS:
                if (!on || !e.is(action == AccessibilityNodeInfo.ACTION_CLICK ? PRESS | FOCUS : FOCUS)) return false;
                asked(e.id, DO_PRESS);
                if (action == AccessibilityNodeInfo.ACTION_CLICK) tell(e.id, AccessibilityEvent.TYPE_VIEW_CLICKED, null);
                return true;
            case AccessibilityNodeInfo.ACTION_SCROLL_FORWARD:
            case AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD:
                boolean more = action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD;
                if (!on || !e.is(more ? MORE : LESS)) return false;
                asked(e.id, more ? DO_MORE : DO_LESS);
                tell(e.id, AccessibilityEvent.TYPE_VIEW_SELECTED, null);
                return true;
            default:
                return false;
        }
    }
}
