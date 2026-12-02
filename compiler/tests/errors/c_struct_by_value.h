/* A library handle the header only declares, as `sqlite3` and `DIR` are on most systems: its
 * fields and size are the library's own. */
typedef struct handle handle;

handle *handle_open(const char *name);
