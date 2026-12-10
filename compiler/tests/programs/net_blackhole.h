#include <stdint.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <sys/socket.h>

/* A listener on 127.0.0.1 that never accepts, with its queue already full, so that a further
   connect to it waits for an answer that never comes (its SYN is dropped), as a connect to a
   host behind a firewall does. Returns the port, or -1. */
static inline int64_t blackhole_port(void) {
    int l = socket(AF_INET, SOCK_STREAM, 0);
    if (l < 0) return -1;
    struct sockaddr_in a;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    socklen_t n = sizeof a;
    if (bind(l, (struct sockaddr *)&a, sizeof a) != 0 || listen(l, 0) != 0) return -1;
    if (getsockname(l, (struct sockaddr *)&a, &n) != 0) return -1;
    for (int i = 0; i < 3; i++) {
        int s = socket(AF_INET, SOCK_STREAM, 0);
        if (s < 0) return -1;
        fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK);
        (void)connect(s, (struct sockaddr *)&a, sizeof a);
    }
    usleep(50000);
    return ntohs(a.sin_port);
}
