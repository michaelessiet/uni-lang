/* Uni's runtime on WASI, for the in-browser playground: there are no processes, so the
 * posix_spawn family exists only so the runtime compiles, and every call fails with ENOSYS. */
#ifndef UNI_WASI_SPAWN_H
#define UNI_WASI_SPAWN_H
#include <errno.h>
#include <sys/types.h>
typedef struct { int unused; } posix_spawn_file_actions_t;
typedef struct { int unused; } posix_spawnattr_t;
#define POSIX_SPAWN_SETPGROUP 0
#define POSIX_SPAWN_SETSIGMASK 0
#define POSIX_SPAWN_SETSIGDEF 0
static inline int posix_spawn_file_actions_init(posix_spawn_file_actions_t *a) { (void)a; return 0; }
static inline int posix_spawn_file_actions_destroy(posix_spawn_file_actions_t *a) { (void)a; return 0; }
static inline int posix_spawn_file_actions_adddup2(posix_spawn_file_actions_t *a, int f, int t) { (void)a; (void)f; (void)t; return 0; }
static inline int posix_spawn_file_actions_addclose(posix_spawn_file_actions_t *a, int f) { (void)a; (void)f; return 0; }
static inline int posix_spawn_file_actions_addopen(posix_spawn_file_actions_t *a, int f, const char *p, int o, mode_t m) { (void)a; (void)f; (void)p; (void)o; (void)m; return 0; }
static inline int posix_spawn_file_actions_addchdir_np(posix_spawn_file_actions_t *a, const char *p) { (void)a; (void)p; return 0; }
static inline int posix_spawnattr_init(posix_spawnattr_t *a) { (void)a; return 0; }
static inline int posix_spawnattr_destroy(posix_spawnattr_t *a) { (void)a; return 0; }
static inline int posix_spawnattr_setflags(posix_spawnattr_t *a, short f) { (void)a; (void)f; return 0; }
static inline int posix_spawnattr_setpgroup(posix_spawnattr_t *a, pid_t p) { (void)a; (void)p; return 0; }
static inline int posix_spawn(pid_t *pid, const char *path, const posix_spawn_file_actions_t *fa, const posix_spawnattr_t *at, char *const argv[], char *const envp[]) { (void)pid; (void)path; (void)fa; (void)at; (void)argv; (void)envp; return ENOSYS; }
static inline int posix_spawnp(pid_t *pid, const char *file, const posix_spawn_file_actions_t *fa, const posix_spawnattr_t *at, char *const argv[], char *const envp[]) { (void)pid; (void)file; (void)fa; (void)at; (void)argv; (void)envp; return ENOSYS; }
#endif
