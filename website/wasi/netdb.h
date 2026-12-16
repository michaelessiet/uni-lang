/* WASI preview 1 has no name lookup: getaddrinfo always fails, so network calls return errors. */
#ifndef UNI_WASI_NETDB_H
#define UNI_WASI_NETDB_H
#include <sys/socket.h>
#include <netinet/in.h>
struct addrinfo { int ai_flags, ai_family, ai_socktype, ai_protocol; socklen_t ai_addrlen; struct sockaddr *ai_addr; char *ai_canonname; struct addrinfo *ai_next; };
#define AI_PASSIVE 1
#define AI_CANONNAME 2
#define AI_NUMERICHOST 4
#define AI_NUMERICSERV 0x400
#define AI_ADDRCONFIG 0x20
#define EAI_FAIL -4
#define EAI_NONAME -2
#define EAI_AGAIN -3
#define EAI_SYSTEM -11
#define NI_MAXHOST 1025
#define NI_MAXSERV 32
#define NI_NUMERICHOST 1
#define NI_NUMERICSERV 2
static inline int getaddrinfo(const char *n, const char *s, const struct addrinfo *h, struct addrinfo **r) { (void)n; (void)s; (void)h; *r = 0; return EAI_FAIL; }
static inline void freeaddrinfo(struct addrinfo *a) { (void)a; }
static inline const char *gai_strerror(int e) { (void)e; return "the network is not available here"; }
static inline int getnameinfo(const struct sockaddr *a, socklen_t l, char *h, socklen_t hl, char *s, socklen_t sl, int f) { (void)a; (void)l; (void)h; (void)hl; (void)s; (void)sl; (void)f; return EAI_FAIL; }
#endif
