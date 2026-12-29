#include <libproc.h>
#include <netdb.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/un.h>
static void list(const char *when) {
    struct proc_fdinfo fds[256];
    int got = proc_pidinfo(getpid(), PROC_PIDLISTFDS, 0, fds, sizeof fds);
    printf("%s: %d bytes\n", when, got);
    for (int i = 0; i < got / (int)sizeof *fds; i++) {
        struct sockaddr_un u; memset(&u, 0, sizeof u); socklen_t n = sizeof u - 1;
        int p = getpeername(fds[i].proc_fd, (struct sockaddr *)&u, &n);
        printf("  fd %d type %d cloexec %d peer %d family %d path %s\n", fds[i].proc_fd, fds[i].proc_fdtype, fcntl(fds[i].proc_fd, F_GETFD), p, u.sun_family, u.sun_path);
    }
}
int main(void) {
    list("start");
    struct addrinfo *r = 0;
    printf("127.0.0.1 %d\n", getaddrinfo("127.0.0.1", "80", 0, &r)); list("after a number");
    printf("localhost %d\n", getaddrinfo("localhost", "80", 0, &r)); list("after localhost");
    printf("example.com %d\n", getaddrinfo("example.com", "80", 0, &r)); list("after example.com");
    fflush(stdout);
    execl("/bin/sh", "sh", "-c", "lsof -p $$", (char *)0);
}
