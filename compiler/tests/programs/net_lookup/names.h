#include <stdint.h>

/* Makes a port of 127.0.0.2 where a connect waits for an answer that never comes, as a connect to
   an address behind a firewall does; false if it cannot. */
int64_t dead_port(int64_t port);
