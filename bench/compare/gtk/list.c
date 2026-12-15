// The benchmark app in C with GTK 4, one mode at a time (SPEC.md, BENCH_MODE):
//   list   a GtkListView over a GtkStringList of 10,000 rows; i inserts 1,000 rows at the top,
//          t restyles every row (a CSS class on the window); with BENCH_OPEN=1 it starts empty
//          and o opens the list
//   chat   a WhatsApp-style chat of 10,000 messages in a GtkListView; s scrolls from the bottom
//          to the top at 24,000 px/s, c appends a message every 16 ms for 5 s, kept at the bottom
//   balls  BENCH_BALLS circles bouncing, drawn with cairo in one GtkDrawingArea
//   grid   o opens a GtkGridView of 1,000 cells; t changes every cell's colour, i adds 100 cells
//          at the start
//   doc    o opens BENCH_DOC in a GtkTextView
// Prints FIRST_FRAME and `BENCH first_frame_ms=` after the window's first paint, and
// `BENCH <name>_ms=` from a key to the paint that shows its change.
#include <gtk/gtk.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define W 400
#define H 700

static const char *css =
    "window { background: #fff; }"
    ".header { min-height: 44px; padding: 0 16px; background: #eee;"
    "          border-bottom: 1px solid #ccc; color: #000; font-weight: bold; font-size: 16px; }"
    "listview { background: #fff; }"
    "listview > row { padding: 0; }"
    ".item { min-height: 51px; padding: 0 16px; }"
    ".title { color: #000; font-weight: bold; font-size: 15px; }"
    ".sub { color: #777; font-size: 13px; }"
    ".alt listview { background: #fff8e1; }"
    ".alt .title { color: #1a56db; }"
    ".alt .sub { color: #b45309; }"
    // chat
    ".bar { min-height: 56px; padding: 0 12px; background: #075e54; color: #fff; }"
    ".avatar { min-width: 36px; min-height: 36px; border-radius: 18px; background: #c9d6df; color: #075e54;"
    "          font-weight: bold; font-size: 14px; }"
    ".name { font-weight: bold; font-size: 16px; }"
    ".status { font-size: 12px; }"
    ".chat, .chat listview { background: #ece5dd; }"
    ".chat listview > row { padding: 2px 10px; background: none; }"
    ".b { padding: 6px 8px 4px; border-radius: 8px; background: #fff; }"
    ".b.out { background: #dcf8c6; }"
    ".msg { color: #111; font-size: 15px; }"
    ".meta { color: #667781; font-size: 11px; }"
    ".input { min-height: 56px; padding: 0 8px; background: #f0f0f0; }"
    ".field { min-height: 40px; border-radius: 20px; background: #fff; padding: 0 14px; color: #8696a0; font-size: 15px; }"
    ".send { min-width: 44px; min-height: 44px; border-radius: 22px; background: #128c7e; }"
    // grid
    "gridview { background: #fff; }"
    "gridview { border-spacing: 0; padding: 0; }"
    "gridview > child { padding: 0; margin: 0; min-width: 50px; min-height: 56px; }"
    ".cell { padding: 0; margin: 0; }"
    ".sq { min-width: 28px; min-height: 28px; border-radius: 4px; padding: 0; margin: 0; }"
    ".lbl { font-size: 11px; color: #333; }"
    // doc
    "textview { font-family: monospace; font-size: 13px; }";

static const char *PALETTE[8] = {"#e53935", "#8e24aa", "#3949ab", "#039be5", "#00897b", "#7cb342", "#fdd835", "#fb8c00"};

static GtkWidget *win, *box, *header;
static const char *mode;

// ---- timing

static double since_start_ms(void) {
    char buf[1024];
    FILE *f = fopen("/proc/self/stat", "r");
    size_t n = f ? fread(buf, 1, sizeof buf - 1, f) : 0;
    if (f) fclose(f);
    buf[n] = 0;
    char *p = strrchr(buf, ')');
    unsigned long long ticks = 0;
    if (p) {
        p += 2;
        for (int field = 3; field < 22 && p; field++) p = strchr(p, ' ') ? strchr(p, ' ') + 1 : NULL;
        if (p) ticks = strtoull(p, NULL, 10);
    }
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return (t.tv_sec + t.tv_nsec / 1e9 - (double)ticks / sysconf(_SC_CLK_TCK)) * 1000;
}

typedef struct {
    const char *name;
    gint64 t0;
} Pending;

static void after_paint_report(GdkFrameClock *clock, gpointer data) {
    Pending *p = data;
    if (p->name) printf("BENCH %s=%.1f\n", p->name, (g_get_monotonic_time() - p->t0) / 1000.0);
    else printf("FIRST_FRAME\nBENCH first_frame_ms=%.1f\n", since_start_ms());
    fflush(stdout);
    g_signal_handlers_disconnect_by_func(clock, after_paint_report, data);
    g_free(p);
}

// Reports `name` (or the first frame, with NULL) after the next paint of the window.
static void report_after_paint(const char *name, gint64 t0) {
    Pending *p = g_new(Pending, 1);
    p->name = name, p->t0 = t0;
    g_signal_connect(gtk_widget_get_frame_clock(win), "after-paint", G_CALLBACK(after_paint_report), p);
    gtk_widget_queue_draw(win);
}

static void on_map(GtkWidget *w, gpointer data) { report_after_paint(NULL, 0); }

static GtkWidget *label(const char *text, const char *cls) {
    GtkWidget *l = gtk_label_new(text);
    gtk_label_set_xalign(GTK_LABEL(l), 0);
    if (cls) gtk_widget_add_css_class(l, cls);
    return l;
}

static GtkWidget *scrolled(GtkWidget *child) {
    GtkWidget *s = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(s), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(s), child);
    gtk_widget_set_vexpand(s, TRUE);
    return s;
}

static void set_count_header(guint n, const char *what) {
    char buf[64];
    if (!strcmp(what, "rows")) snprintf(buf, sizeof buf, "%u,%03u rows", n / 1000, n % 1000);
    else snprintf(buf, sizeof buf, "Grid: %u cells", n);
    gtk_label_set_text(GTK_LABEL(header), buf);
}

// ---- list

static GtkStringList *rows;
static GtkWidget *list_view;

static void list_setup(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_widget_add_css_class(b, "item");
    gtk_widget_set_valign(b, GTK_ALIGN_CENTER);
    gtk_box_append(GTK_BOX(b), label(NULL, "title"));
    gtk_box_append(GTK_BOX(b), label(NULL, "sub"));
    gtk_list_item_set_child(item, b);
}

static void list_bind(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_list_item_get_child(item);
    guint i = gtk_list_item_get_position(item);
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_first_child(b)),
                       gtk_string_object_get_string(gtk_list_item_get_item(item)));
    char buf[64];
    snprintf(buf, sizeof buf, "Item number %u of %u", i, g_list_model_get_n_items(G_LIST_MODEL(rows)));
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_last_child(b)), buf);
}

static void list_show(void) {
    GtkListItemFactory *factory = gtk_signal_list_item_factory_new();
    g_signal_connect(factory, "setup", G_CALLBACK(list_setup), NULL);
    g_signal_connect(factory, "bind", G_CALLBACK(list_bind), NULL);
    list_view = gtk_list_view_new(GTK_SELECTION_MODEL(gtk_no_selection_new(G_LIST_MODEL(g_object_ref(rows)))), factory);
    gtk_list_view_set_show_separators(GTK_LIST_VIEW(list_view), TRUE);
    gtk_box_append(GTK_BOX(box), scrolled(list_view));
    set_count_header(g_list_model_get_n_items(G_LIST_MODEL(rows)), "rows");
}

static void list_key(guint key, gint64 t0) {
    if (key == GDK_KEY_o && !list_view) {
        list_show();
        report_after_paint("list_open_ms", t0);
    } else if (key == GDK_KEY_i && list_view) {
        char *fresh[1001];
        for (int k = 0; k < 1000; k++) fresh[k] = g_strdup_printf("New row %d", k);
        fresh[1000] = NULL;
        gtk_string_list_splice(rows, 0, 0, (const char *const *)fresh);
        for (int k = 0; k < 1000; k++) g_free(fresh[k]);
        set_count_header(g_list_model_get_n_items(G_LIST_MODEL(rows)), "rows");
        gtk_list_view_scroll_to(GTK_LIST_VIEW(list_view), 0, GTK_LIST_SCROLL_NONE, NULL);
        report_after_paint("insert_ms", t0);
    } else if (key == GDK_KEY_t && list_view) {
        if (gtk_widget_has_css_class(win, "alt")) gtk_widget_remove_css_class(win, "alt");
        else gtk_widget_add_css_class(win, "alt");
        report_after_paint("restyle_ms", t0);
    }
}

static void list_mode(void) {
    rows = gtk_string_list_new(NULL);
    for (int i = 0; i < 10000; i++) gtk_string_list_take(rows, g_strdup_printf("Row %d", i));
    if (getenv("BENCH_OPEN") && !strcmp(getenv("BENCH_OPEN"), "1")) gtk_label_set_text(GTK_LABEL(header), "List");
    else list_show();
}

// ---- chat (the message generator is the same in every app: SPEC.md)

static const char *WORDS[] = {"lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit", "sed",
    "do", "eiusmod", "tempor", "incididunt", "ut", "labore", "et", "dolore", "magna", "aliqua", "enim", "ad", "minim",
    "veniam", "quis", "nostrud", "exercitation", "ullamco", "laboris", "nisi", "aliquip", "ex", "ea", "commodo",
    "consequat", "duis", "aute", "irure", "in", "reprehenderit", "voluptate", "velit", "esse", "cillum", "fugiat",
    "nulla", "pariatur"};
#define NWORDS (sizeof WORDS / sizeof *WORDS)

static int message(guint i, char *text, size_t cap, char *meta, size_t mcap) {
    uint32_t h = (uint32_t)i * 2654435761u;
    unsigned n = 1 + h % 12;
    if (h % 5 == 0) n += 12 + (h >> 8) % 20;
    unsigned start = (h >> 4) % NWORDS;
    size_t len = 0;
    text[0] = 0;
    for (unsigned k = 0; k < n; k++) len += snprintf(text + len, cap - len, k ? " %s" : "%s", WORDS[(start + k) % NWORDS]);
    text[0] = g_ascii_toupper(text[0]);
    int sent = ((h >> 12) & 1) == 0;
    snprintf(meta, mcap, sent ? "%02u:%02u <span foreground=\"#34b7f1\">✓✓</span>" : "%02u:%02u", (9 + i / 60) % 24, i % 60);
    return sent;
}

static GtkStringList *msgs;
static GtkWidget *chat_view, *chat_scroller;
static gint64 anim_t0;
static double anim_from;
static guint appended;

static void chat_setup(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_widget_add_css_class(b, "b");
    GtkWidget *t = label(NULL, "msg");
    gtk_label_set_wrap(GTK_LABEL(t), TRUE);
    gtk_label_set_wrap_mode(GTK_LABEL(t), PANGO_WRAP_WORD_CHAR);
    gtk_label_set_max_width_chars(GTK_LABEL(t), 30);
    GtkWidget *m = label(NULL, "meta");
    gtk_widget_set_halign(m, GTK_ALIGN_END);
    gtk_box_append(GTK_BOX(b), t);
    gtk_box_append(GTK_BOX(b), m);
    gtk_list_item_set_child(item, b);
}

static void chat_bind(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_list_item_get_child(item);
    char text[512], meta[128];
    int sent = message(gtk_list_item_get_position(item), text, sizeof text, meta, sizeof meta);
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_first_child(b)), text);
    gtk_label_set_markup(GTK_LABEL(gtk_widget_get_last_child(b)), meta);
    gtk_widget_set_halign(b, sent ? GTK_ALIGN_END : GTK_ALIGN_START);
    if (sent) gtk_widget_add_css_class(b, "out");
    else gtk_widget_remove_css_class(b, "out");
}

// The chat follows its newest message while `stick` is set: whenever the list's height
// changes (rows measured, a message added), it scrolls to the end again.
// GtkListView only knows the heights of the rows it has built, so the end is reached with
// `gtk_list_view_scroll_to` the last row, once the change has been laid out.
static gboolean stick = TRUE;
static guint end_idle;

static gboolean scroll_to_end(gpointer data) {
    end_idle = 0;
    if (stick)
        gtk_list_view_scroll_to(GTK_LIST_VIEW(chat_view), g_list_model_get_n_items(G_LIST_MODEL(msgs)) - 1,
                                GTK_LIST_SCROLL_NONE, NULL);
    return G_SOURCE_REMOVE;
}

static void keep_at_end(GtkAdjustment *adj, gpointer data) {
    if (stick && !end_idle) end_idle = g_idle_add_full(G_PRIORITY_HIGH_IDLE, scroll_to_end, NULL, NULL);
}

static gboolean scroll_tick(GtkWidget *w, GdkFrameClock *clock, gpointer data) {
    GtkAdjustment *adj = gtk_scrolled_window_get_vadjustment(GTK_SCROLLED_WINDOW(chat_scroller));
    double s = (gdk_frame_clock_get_frame_time(clock) - anim_t0) / 1e6;
    if (anim_t0 == 0) anim_t0 = gdk_frame_clock_get_frame_time(clock), s = 0;
    double v = anim_from - 24000 * s;
    gtk_adjustment_set_value(adj, v > 0 ? v : 0);
    return v > 0 ? G_SOURCE_CONTINUE : G_SOURCE_REMOVE;
}

static gboolean append_tick(gpointer data) {
    char buf[16];
    snprintf(buf, sizeof buf, "%u", g_list_model_get_n_items(G_LIST_MODEL(msgs)));
    gtk_string_list_append(msgs, buf);
    return g_get_monotonic_time() - anim_t0 < 5000000 ? G_SOURCE_CONTINUE : G_SOURCE_REMOVE;
}

static void chat_key(guint key, gint64 t0) {
    if (key == GDK_KEY_s) {
        stick = FALSE;
        anim_t0 = 0;
        anim_from = gtk_adjustment_get_value(gtk_scrolled_window_get_vadjustment(GTK_SCROLLED_WINDOW(chat_scroller)));
        gtk_widget_add_tick_callback(chat_view, scroll_tick, NULL, NULL);
    } else if (key == GDK_KEY_c) {
        stick = TRUE;
        anim_t0 = g_get_monotonic_time();
        g_timeout_add(16, append_tick, NULL);
    }
}

static void chat_mode(void) {
    gtk_widget_add_css_class(win, "chat");
    GtkWidget *bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
    gtk_widget_add_css_class(bar, "bar");
    GtkWidget *av = gtk_label_new("AL");
    gtk_widget_add_css_class(av, "avatar");
    gtk_widget_set_valign(av, GTK_ALIGN_CENTER);
    GtkWidget *who = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_set_valign(who, GTK_ALIGN_CENTER);
    gtk_box_append(GTK_BOX(who), label("Alice Lee", "name"));
    gtk_box_append(GTK_BOX(who), label("online", "status"));
    gtk_box_append(GTK_BOX(bar), av);
    gtk_box_append(GTK_BOX(bar), who);
    gtk_box_remove(GTK_BOX(box), header);
    gtk_box_append(GTK_BOX(box), bar);

    msgs = gtk_string_list_new(NULL);
    char buf[16];
    for (int i = 0; i < 10000; i++) {
        snprintf(buf, sizeof buf, "%d", i);
        gtk_string_list_append(msgs, buf);
    }
    GtkListItemFactory *factory = gtk_signal_list_item_factory_new();
    g_signal_connect(factory, "setup", G_CALLBACK(chat_setup), NULL);
    g_signal_connect(factory, "bind", G_CALLBACK(chat_bind), NULL);
    chat_view = gtk_list_view_new(GTK_SELECTION_MODEL(gtk_no_selection_new(G_LIST_MODEL(msgs))), factory);
    chat_scroller = scrolled(chat_view);
    gtk_box_append(GTK_BOX(box), chat_scroller);

    GtkWidget *input = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    gtk_widget_add_css_class(input, "input");
    GtkWidget *field = label("Message", "field");
    gtk_widget_set_hexpand(field, TRUE);
    gtk_widget_set_valign(field, GTK_ALIGN_CENTER);
    GtkWidget *send = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_add_css_class(send, "send");
    gtk_widget_set_valign(send, GTK_ALIGN_CENTER);
    gtk_box_append(GTK_BOX(input), field);
    gtk_box_append(GTK_BOX(input), send);
    gtk_box_append(GTK_BOX(box), input);
    g_signal_connect(gtk_scrolled_window_get_vadjustment(GTK_SCROLLED_WINDOW(chat_scroller)), "changed",
                     G_CALLBACK(keep_at_end), NULL);
}

// ---- balls

typedef struct {
    double x, y, r, vx, vy, cr, cg, cb;
} Ball;
static Ball *balls;
static int nballs;
static gint64 last_frame;
static uint32_t seed = 12345;

static double rnd(void) {
    seed = (seed * 1103515245u + 12345u) & 0x7fffffffu;
    return seed / 2147483648.0;
}

static void balls_draw(GtkDrawingArea *area, cairo_t *cr, int w, int h, gpointer data) {
    cairo_set_source_rgb(cr, 1, 1, 1);
    cairo_paint(cr);
    for (int k = 0; k < nballs; k++) {
        Ball *b = &balls[k];
        cairo_set_source_rgb(cr, b->cr, b->cg, b->cb);
        cairo_arc(cr, b->x, b->y, b->r, 0, 2 * M_PI);
        cairo_fill(cr);
    }
}

static gboolean balls_tick(GtkWidget *w, GdkFrameClock *clock, gpointer data) {
    gint64 t = gdk_frame_clock_get_frame_time(clock);
    double dt = last_frame ? (t - last_frame) / 1e6 : 0;
    if (dt > 0.05) dt = 0.05;
    last_frame = t;
    for (int k = 0; k < nballs; k++) {
        Ball *b = &balls[k];
        b->x += b->vx * dt, b->y += b->vy * dt;
        if (b->x < b->r) b->x = b->r, b->vx = fabs(b->vx);
        if (b->x > W - b->r) b->x = W - b->r, b->vx = -fabs(b->vx);
        if (b->y < b->r) b->y = b->r, b->vy = fabs(b->vy);
        if (b->y > H - b->r) b->y = H - b->r, b->vy = -fabs(b->vy);
    }
    gtk_widget_queue_draw(w);
    return G_SOURCE_CONTINUE;
}

static void balls_mode(void) {
    nballs = getenv("BENCH_BALLS") ? atoi(getenv("BENCH_BALLS")) : 1000;
    balls = calloc(nballs ? nballs : 1, sizeof *balls);
    for (int k = 0; k < nballs; k++) {
        Ball *b = &balls[k];
        b->x = rnd() * W, b->y = rnd() * H, b->r = 4 + rnd() * 8;
        b->vx = 50 + rnd() * 200;
        if (rnd() < 0.5) b->vx = -b->vx;
        b->vy = 50 + rnd() * 200;
        if (rnd() < 0.5) b->vy = -b->vy;
        b->cr = (30 + (int)(rnd() * 200)) / 255.0, b->cg = (30 + (int)(rnd() * 200)) / 255.0,
        b->cb = (30 + (int)(rnd() * 200)) / 255.0;
    }
    gtk_box_remove(GTK_BOX(box), header);
    GtkWidget *area = gtk_drawing_area_new();
    gtk_drawing_area_set_draw_func(GTK_DRAWING_AREA(area), balls_draw, NULL, NULL);
    gtk_widget_set_vexpand(area, TRUE);
    gtk_box_append(GTK_BOX(box), area);
    gtk_widget_add_tick_callback(area, balls_tick, NULL, NULL);
}

// ---- grid: the colour of a cell is CSS, `.s<shift> .k<id % 8>`, so a restyle is one class.

static GtkStringList *cells;
static GtkWidget *grid_view;
static int shift, made = 1000;

static void grid_setup(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_box_new(GTK_ORIENTATION_VERTICAL, 3);
    gtk_widget_add_css_class(b, "cell");
    gtk_widget_set_valign(b, GTK_ALIGN_CENTER);
    GtkWidget *sq = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
    gtk_widget_add_css_class(sq, "sq");
    gtk_widget_set_halign(sq, GTK_ALIGN_CENTER);
    GtkWidget *l = gtk_label_new(NULL);
    gtk_widget_add_css_class(l, "lbl");
    gtk_box_append(GTK_BOX(b), sq);
    gtk_box_append(GTK_BOX(b), l);
    gtk_list_item_set_child(item, b);
}

static void grid_bind(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *b = gtk_list_item_get_child(item);
    const char *s = gtk_string_object_get_string(gtk_list_item_get_item(item));
    int id = atoi(s[0] == 'N' ? s + 1 : s) + (s[0] == 'N' ? 1000 : 0);
    char cls[8];
    snprintf(cls, sizeof cls, "k%d", id % 8);
    GtkWidget *sq = gtk_widget_get_first_child(b);
    const char *only[] = {cls, "sq", NULL};
    gtk_widget_set_css_classes(sq, only);
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_last_child(b)), s);
}

static void grid_key(guint key, gint64 t0) {
    if (key == GDK_KEY_o && !grid_view) {
        GtkListItemFactory *factory = gtk_signal_list_item_factory_new();
        g_signal_connect(factory, "setup", G_CALLBACK(grid_setup), NULL);
        g_signal_connect(factory, "bind", G_CALLBACK(grid_bind), NULL);
        grid_view = gtk_grid_view_new(GTK_SELECTION_MODEL(gtk_no_selection_new(G_LIST_MODEL(cells))), factory);
        gtk_grid_view_set_min_columns(GTK_GRID_VIEW(grid_view), 8);
        gtk_grid_view_set_max_columns(GTK_GRID_VIEW(grid_view), 8);
        gtk_widget_add_css_class(grid_view, "s0");
        gtk_box_append(GTK_BOX(box), scrolled(grid_view));
        set_count_header(g_list_model_get_n_items(G_LIST_MODEL(cells)), "cells");
        report_after_paint("grid_open_ms", t0);
    } else if (key == GDK_KEY_t && grid_view) {
        char cls[8];
        snprintf(cls, sizeof cls, "s%d", shift % 8);
        gtk_widget_remove_css_class(grid_view, cls);
        shift++;
        snprintf(cls, sizeof cls, "s%d", shift % 8);
        gtk_widget_add_css_class(grid_view, cls);
        report_after_paint("grid_restyle_ms", t0);
    } else if (key == GDK_KEY_i && grid_view) {
        char *fresh[101];
        for (int k = 0; k < 100; k++) fresh[k] = g_strdup_printf("N%d", made++ - 1000);
        fresh[100] = NULL;
        gtk_string_list_splice(cells, 0, 0, (const char *const *)fresh);
        for (int k = 0; k < 100; k++) g_free(fresh[k]);
        set_count_header(g_list_model_get_n_items(G_LIST_MODEL(cells)), "cells");
        report_after_paint("grid_insert_ms", t0);
    }
}

static void grid_mode(void) {
    gtk_label_set_text(GTK_LABEL(header), "Grid");
    cells = gtk_string_list_new(NULL);
    for (int k = 0; k < 1000; k++) gtk_string_list_take(cells, g_strdup_printf("%d", k));
    GString *g = g_string_new(NULL);
    for (int s = 0; s < 8; s++)
        for (int k = 0; k < 8; k++) g_string_append_printf(g, ".s%d .k%d { background: %s; }", s, k, PALETTE[(k + s) % 8]);
    GtkCssProvider *p = gtk_css_provider_new();
    gtk_css_provider_load_from_string(p, g->str);
    gtk_style_context_add_provider_for_display(gdk_display_get_default(), GTK_STYLE_PROVIDER(p),
                                               GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    g_string_free(g, TRUE);
}

// ---- doc

static GtkWidget *doc_view;

static void doc_key(guint key, gint64 t0) {
    if (key != GDK_KEY_o || doc_view) return;
    char *text = NULL;
    gsize len = 0;
    if (!g_file_get_contents(getenv("BENCH_DOC"), &text, &len, NULL)) return;
    doc_view = gtk_text_view_new();
    gtk_text_view_set_monospace(GTK_TEXT_VIEW(doc_view), TRUE);
    gtk_text_buffer_set_text(gtk_text_view_get_buffer(GTK_TEXT_VIEW(doc_view)), text, (int)len);
    g_free(text);
    GtkWidget *s = gtk_scrolled_window_new();
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(s), doc_view);
    gtk_widget_set_vexpand(s, TRUE);
    gtk_box_append(GTK_BOX(box), s);
    char buf[64];
    snprintf(buf, sizeof buf, "Document: %.1f MB", len / 1e6);
    gtk_label_set_text(GTK_LABEL(header), buf);
    report_after_paint("doc_open_ms", t0);
}

// ---- the window

static gboolean on_key(GtkEventControllerKey *c, guint key, guint code, GdkModifierType state, gpointer data) {
    gint64 t0 = g_get_monotonic_time();
    if (!strcmp(mode, "list")) list_key(key, t0);
    else if (!strcmp(mode, "chat")) chat_key(key, t0);
    else if (!strcmp(mode, "grid")) grid_key(key, t0);
    else if (!strcmp(mode, "doc")) doc_key(key, t0);
    return TRUE;
}

static void activate(GtkApplication *app, gpointer data) {
    GtkCssProvider *p = gtk_css_provider_new();
    gtk_css_provider_load_from_string(p, css);
    gtk_style_context_add_provider_for_display(gdk_display_get_default(), GTK_STYLE_PROVIDER(p),
                                               GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    win = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(win), "List");
    gtk_window_set_default_size(GTK_WINDOW(win), W, H);
    box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    header = label("10,000 rows", "header");
    gtk_box_append(GTK_BOX(box), header);
    gtk_window_set_child(GTK_WINDOW(win), box);

    mode = getenv("BENCH_MODE") ? getenv("BENCH_MODE") : "list";
    if (!strcmp(mode, "chat")) chat_mode();
    else if (!strcmp(mode, "balls")) balls_mode();
    else if (!strcmp(mode, "grid")) grid_mode();
    else if (!strcmp(mode, "doc")) gtk_label_set_text(GTK_LABEL(header), "Document");
    else list_mode();

    GtkEventController *keys = gtk_event_controller_key_new();
    g_signal_connect(keys, "key-pressed", G_CALLBACK(on_key), NULL);
    gtk_widget_add_controller(win, keys);
    g_signal_connect(win, "map", G_CALLBACK(on_map), NULL);
    gtk_window_present(GTK_WINDOW(win));
}

int main(int argc, char **argv) {
    GtkApplication *app = gtk_application_new("dev.uni.bench.List", G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    g_object_unref(app);
    return status;
}
