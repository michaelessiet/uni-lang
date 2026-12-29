/* `getaddrinfo` for `main.uni`, in place of the system's: names that no resolver has.

   slow.test  an answer that takes 20 seconds, as from a name server that does not answer
   two.test   127.0.0.2, where nothing answers (`dead_port`), then 127.0.0.1
   1.2.3.4    an address is itself */
#include "names.h"
#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static struct addrinfo *address(const char *ip, const char *port) {
    struct sockaddr_in a;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((unsigned short)atoi(port));
    if (inet_pton(AF_INET, ip, &a.sin_addr) != 1) return NULL;
    struct addrinfo *r = calloc(1, sizeof *r + sizeof a);
    r->ai_family = AF_INET;
    r->ai_socktype = SOCK_STREAM;
    r->ai_addrlen = sizeof a;
    r->ai_addr = (struct sockaddr *)(r + 1);
    memcpy(r->ai_addr, &a, sizeof a);
    return r;
}

int getaddrinfo(const char *restrict host, const char *restrict port, const struct addrinfo *restrict hints, struct addrinfo **restrict out) {
    *out = address(host ? host : "127.0.0.1", port);
    if (*out) return 0;
    if (hints && (hints->ai_flags & AI_NUMERICHOST)) return EAI_NONAME;
    if (strcmp(host, "slow.test") == 0) {
        sleep(20);
        *out = address("127.0.0.1", port);
        return 0;
    }
    if (strcmp(host, "two.test") == 0) {
        *out = address("127.0.0.2", port);
        (*out)->ai_next = address("127.0.0.1", port);
        return 0;
    }
    return EAI_NONAME;
}

void freeaddrinfo(struct addrinfo *a) {
    while (a) {
        struct addrinfo *next = a->ai_next;
        free(a);
        a = next;
    }
}

int64_t dead_port(int64_t port) {
#ifdef __APPLE__
    /* macOS drops a SYN to an address of 127/8 that no interface has. */
    (void)port;
    return 1;
#else
    /* A listener that never accepts, with its queue full: a further connect's SYN is dropped. */
    int l = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((unsigned short)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK + 1);
    if (l < 0 || bind(l, (struct sockaddr *)&a, sizeof a) != 0 || listen(l, 0) != 0) return 0;
    for (int i = 0; i < 3; i++) {
        int s = socket(AF_INET, SOCK_STREAM, 0);
        if (s < 0) return 0;
        fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK);
        (void)connect(s, (struct sockaddr *)&a, sizeof a);
    }
    usleep(50000);
    return 1;
#endif
}
