// The list benchmark app in C with GTK 4: a GtkListView over a GtkStringList of 10,000 rows.
// Prints FIRST_FRAME after the window's first paint.
#include <gtk/gtk.h>
#include <stdio.h>

#define COUNT 10000

static const char *css =
    "window { background: #fff; }"
    ".header { min-height: 44px; padding: 0 16px; background: #eee;"
    "          border-bottom: 1px solid #ccc; color: #000; font-weight: bold; font-size: 16px; }"
    "listview { background: #fff; }"
    "listview > row { padding: 0; }"
    ".item { min-height: 51px; padding: 0 16px; }"
    ".title { color: #000; font-weight: bold; font-size: 15px; }"
    ".sub { color: #777; font-size: 13px; }";

static void setup(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_widget_add_css_class(box, "item");
    gtk_widget_set_valign(box, GTK_ALIGN_CENTER);
    GtkWidget *title = gtk_label_new(NULL), *sub = gtk_label_new(NULL);
    gtk_widget_add_css_class(title, "title");
    gtk_widget_add_css_class(sub, "sub");
    gtk_label_set_xalign(GTK_LABEL(title), 0);
    gtk_label_set_xalign(GTK_LABEL(sub), 0);
    gtk_box_append(GTK_BOX(box), title);
    gtk_box_append(GTK_BOX(box), sub);
    gtk_list_item_set_child(item, box);
}

static void bind(GtkSignalListItemFactory *f, GtkListItem *item, gpointer data) {
    GtkWidget *box = gtk_list_item_get_child(item);
    guint i = gtk_list_item_get_position(item);
    char buf[64];
    snprintf(buf, sizeof buf, "Row %u", i);
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_first_child(box)), buf);
    snprintf(buf, sizeof buf, "Item number %u of %d", i, COUNT);
    gtk_label_set_text(GTK_LABEL(gtk_widget_get_last_child(box)), buf);
}

static void after_paint(GdkFrameClock *clock, gpointer win) {
    fputs("FIRST_FRAME\n", stdout);
    fflush(stdout);
    g_signal_handlers_disconnect_by_func(clock, after_paint, win);
}

static void on_map(GtkWidget *win, gpointer data) {
    g_signal_connect(gtk_widget_get_frame_clock(win), "after-paint", G_CALLBACK(after_paint), win);
}

static void activate(GtkApplication *app, gpointer data) {
    GtkCssProvider *p = gtk_css_provider_new();
    gtk_css_provider_load_from_string(p, css);
    gtk_style_context_add_provider_for_display(gdk_display_get_default(), GTK_STYLE_PROVIDER(p),
                                               GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);

    // The model: one string per row (the row's text is made when it is bound).
    GtkStringList *list = gtk_string_list_new(NULL);
    for (int i = 0; i < COUNT; i++) gtk_string_list_take(list, g_strdup_printf("%d", i));

    GtkListItemFactory *factory = gtk_signal_list_item_factory_new();
    g_signal_connect(factory, "setup", G_CALLBACK(setup), NULL);
    g_signal_connect(factory, "bind", G_CALLBACK(bind), NULL);
    GtkWidget *view = gtk_list_view_new(GTK_SELECTION_MODEL(gtk_no_selection_new(G_LIST_MODEL(list))), factory);
    gtk_list_view_set_show_separators(GTK_LIST_VIEW(view), TRUE);

    GtkWidget *scroller = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(scroller), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroller), view);
    gtk_widget_set_vexpand(scroller, TRUE);

    GtkWidget *header = gtk_label_new("10,000 rows");
    gtk_label_set_xalign(GTK_LABEL(header), 0);
    gtk_widget_add_css_class(header, "header");

    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_box_append(GTK_BOX(box), header);
    gtk_box_append(GTK_BOX(box), scroller);

    GtkWidget *win = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(win), "List");
    gtk_window_set_default_size(GTK_WINDOW(win), 400, 700);
    gtk_window_set_child(GTK_WINDOW(win), box);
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
