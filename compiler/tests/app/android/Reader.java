import android.app.UiAutomation;
import android.graphics.Rect;
import android.os.HandlerThread;
import android.os.Looper;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import java.lang.reflect.Constructor;
import java.util.ArrayList;
import java.util.List;

/**
 * Reads and works an app on a device as TalkBack does, by what it tells the system of itself, for
 * the test `android_talkback_on_a_device` (compiler/tests/build.rs). It runs from a shell, as
 * Android's own `uiautomator` command does:
 *
 *     CLASSPATH=/data/local/tmp/reader.dex app_process / Reader STEP...
 *
 * A step is `tree`, which prints everything there is, a line each; or what to do with the element
 * whose words begin with what comes after: `press=`, `at=` (TalkBack's cursor comes to it),
 * `more=`, `less=`, `wait=`, or `tap=`, which prints where it is for a real tap. Made with
 *
 *     javac -source 8 -target 8 -bootclasspath android.jar Reader.java
 *     dalvik-exchange --dex --output=reader.dex Reader*.class
 */
public final class Reader {
    static UiAutomation phone;
    static final List<String> heard = new ArrayList<String>();

    public static void main(String[] steps) throws Exception {
        HandlerThread t = new HandlerThread("reader");
        t.start();
        Object way = Class.forName("android.app.UiAutomationConnection").getDeclaredConstructor().newInstance();
        Constructor<?> make = UiAutomation.class.getDeclaredConstructor(Looper.class, Class.forName("android.app.IUiAutomationConnection"));
        make.setAccessible(true);
        phone = (UiAutomation) make.newInstance(t.getLooper(), way);
        UiAutomation.class.getMethod("connect").invoke(phone);
        phone.setOnAccessibilityEventListener(new UiAutomation.OnAccessibilityEventListener() {
            public void onAccessibilityEvent(AccessibilityEvent e) {
                String type = AccessibilityEvent.eventTypeToString(e.getEventType());
                synchronized (heard) {
                    heard.add(type + " " + e.getText());
                }
            }
        });
        int failed = 0;
        for (String step : steps) {
            int i = step.indexOf('=');
            String what = i < 0 ? step : step.substring(0, i), words = i < 0 ? "" : step.substring(i + 1);
            if (!step(what, words)) {
                System.out.println("NO " + step);
                failed = 1;
                break;
            }
            Thread.sleep(500);
        }
        if (failed != 0) print(phone.getRootInActiveWindow(), 0);
        System.out.println(failed == 0 ? "DONE" : "FAILED");
        System.out.flush();
        System.exit(failed);
    }

    static boolean step(String what, String words) throws Exception {
        if (what.equals("tree")) {
            print(phone.getRootInActiveWindow(), 0);
            return true;
        }
        if (what.equals("heard")) {
            synchronized (heard) {
                for (String s : heard) if (s.startsWith(words)) System.out.println("heard " + s);
            }
            return true;
        }
        AccessibilityNodeInfo n = null;
        for (int k = 0; k < 50 && n == null; k++) {
            if (k > 0) Thread.sleep(200);
            n = find(phone.getRootInActiveWindow(), words);
        }
        if (n == null) return false;
        if (what.equals("wait")) return true;
        if (what.equals("tap")) {
            Rect r = new Rect();
            n.getBoundsInScreen(r);
            System.out.println("at " + r.centerX() + " " + r.centerY());
            return true;
        }
        if (what.equals("press")) return n.performAction(AccessibilityNodeInfo.ACTION_CLICK);
        if (what.equals("at")) return n.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
        if (what.equals("more")) return n.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
        if (what.equals("less")) return n.performAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD);
        return false;
    }

    static String get(AccessibilityNodeInfo n, String name) {
        try {
            Object o = AccessibilityNodeInfo.class.getMethod(name).invoke(n);
            return o == null ? "" : o.toString();
        } catch (ReflectiveOperationException e) {
            return "";
        }
    }

    static String words(AccessibilityNodeInfo n) {
        String s = n.getText() == null ? "" : n.getText().toString();
        if (n.getContentDescription() != null && n.getContentDescription().length() > 0) s = n.getContentDescription().toString();
        return n.isEditable() || s.isEmpty() ? get(n, "getHintText") : s;
    }

    static AccessibilityNodeInfo find(AccessibilityNodeInfo n, String words) {
        if (n == null) return null;
        if (words(n).startsWith(words) && !words(n).isEmpty()) return n;
        for (int i = 0; i < n.getChildCount(); i++) {
            AccessibilityNodeInfo in = find(n.getChild(i), words);
            if (in != null) return in;
        }
        return null;
    }

    static void print(AccessibilityNodeInfo n, int depth) {
        if (n == null) {
            System.out.println("nothing");
            return;
        }
        if (!words(n).isEmpty()) {
            Rect r = new Rect();
            n.getBoundsInScreen(r);
            String c = String.valueOf(n.getClassName());
            StringBuilder s = new StringBuilder("| " + c.substring(c.lastIndexOf('.') + 1) + " \"" + words(n).replace("\n", "\\n") + "\"");
            if (n.isEditable()) s.append(" = \"" + n.getText() + "\"");
            if (get(n, "isHeading").equals("true")) s.append(" heading");
            if (n.isCheckable()) s.append(n.isChecked() ? " on" : " off");
            if (n.isSelected()) s.append(" selected");
            if (!n.isEnabled()) s.append(" disabled");
            if (n.isPassword()) s.append(" secure");
            if (n.isClickable()) s.append(" presses");
            if (n.isFocused()) s.append(" focused");
            if (n.isAccessibilityFocused()) s.append(" here");
            s.append(" " + r.left + "," + r.top + " " + r.right + "," + r.bottom);
            System.out.println(s);
        }
        for (int i = 0; i < n.getChildCount(); i++) print(n.getChild(i), depth + 1);
    }
}
