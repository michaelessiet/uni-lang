/* What X11's headers do: object-like macros named as Uni names its variants, and handles
 * that are pointers to structs the header never defines. */
#define Bool int
#define Status int
#define True 1
#define False 0
#define None 0L
#define Always 2
#define Top 1
#define Bottom 2

typedef struct _Handle *Handle;
struct _Other;
typedef struct _Other *OtherHandle;

static int handle_store;

static inline Handle handle_open(void) { return (Handle)&handle_store; }
static inline Bool handle_is_open(Handle h) { return h == (Handle)&handle_store ? True : False; }
static inline int other_is_none(OtherHandle o) { return o == None; }
