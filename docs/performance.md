# Performance under load

How the standard library holds up under sustained, real load: the `http` server and client,
the database pools, long soak runs watched for leaks, and the async runtime under stress. The
scripts are in [`bench/load/`](../bench/load/); everything here can be run again with the
commands in [Reproducing](#reproducing). For compute kernels against C see
[bench/README.md](../bench/README.md), and for compile times
[compile-performance.md](compile-performance.md).

## The machine

A shared virtual machine: 4 cores of an Intel Xeon at 2.1 GHz (one thread per core), 15 GB of
memory, Linux 6.18, Ubuntu 24.04, gcc 13.3 and clang 18. Other jobs ran beside these
measurements, so each number is the median of three runs or more, and comparisons were run
in turns (`bench/load/ab.py`) rather than far apart in time. The load generator (wrk 4.1, two
threads) runs on the same 4 cores as the server, which caps every server's throughput and
favours servers that use one core: the Uni server's event loop is one thread, while Go's
net/http uses every core.

Baselines: Go 1.24 `net/http` for the server and client (bench/load/go), libpq through
`pgbench`, `redis-benchmark` and `mariadb-slap` for the databases. Rust hyper was not
installed.

The numbers below were measured before release builds checked indexes and slices
([decision 0011](decisions/0011-release-bounds-checks.md)). They were not measured again
after it: the standard library's parsing indexes text much as the CSV benchmark does, and
that benchmark ([bench/csv](../bench/csv/README.md), 5 MB, counted by valgrind) ran
776,705,146 instructions before the change and 776,709,957 after, 0.0006% more.

## The http server

`bench/load/server.uni` has four routes: `GET /plaintext` (13 bytes), `POST /echo` (parses a
JSON body and sends it back), `GET /sleep` (waits on a 10 ms timer) and `GET /stream` (eight
chunks through a channel). `bench/load/go` is the same server in Go. wrk drives each with
keep-alive connections, with `connection: close` (a new connection per request), and over
TLS (keep-alive, a 2048-bit RSA certificate).

Medians of three 5 s runs (`python3 bench/load/http_bench.py --duration 5`); no run had an
error. Go spreads over all four cores and the Uni server's event loop uses one, so where both
are bound by the processor Go is ahead by about the number of cores it can use; where the
handler waits (`/sleep` at 64 connections), they are the same. The `close` rows at 1,000
connections were measured before the listen backlog was raised (below); and `stream` before
streamed pieces were written together.

**Keep-alive** (req/s; latency in ms):

| Route | Conns | Uni req/s | p50 | p99 | p99.9 | Go req/s | p50 | p99 | p99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| plaintext | 1 | 22,852 | 0.04 | 0.34 | 2.60 | 16,676 | 0.05 | 0.28 | 2.00 |
| plaintext | 64 | 95,888 | 0.65 | 1.39 | 2.92 | 140,370 | 0.30 | 4.77 | 8.24 |
| plaintext | 1,000 | 72,511 | 13 | 23 | 29 | 159,316 | 5.02 | 25 | 37 |
| plaintext | 10,000 | 40,950 | 222 | 269 | 1486 | 134,582 | 64 | 112 | 137 |
| echo | 1 | 19,882 | 0.05 | 0.31 | 2.10 | 15,714 | 0.06 | 1.51 | 2.54 |
| echo | 64 | 72,312 | 0.82 | 2.26 | 4.81 | 100,530 | 0.47 | 7.38 | 12 |
| echo | 1,000 | 53,638 | 18 | 30 | 37 | 118,969 | 7.01 | 35 | 51 |
| echo | 10,000 | 29,634 | 281 | 393 | 770 | 96,392 | 99 | 148 | 162 |
| sleep | 1 | 96 | 10 | 11 | 12 | 95 | 11 | 12 | 13 |
| sleep | 64 | 5,893 | 11 | 12 | 14 | 5,826 | 11 | 12 | 13 |
| sleep | 1,000 | 50,112 | 19 | 28 | 33 | 83,670 | 11 | 19 | 23 |
| sleep | 10,000 | 35,975 | 258 | 308 | 400 | 121,304 | 77 | 143 | 169 |
| stream | 1 | 11,345 | 0.09 | 0.37 | 5.04 | 7,182 | 0.13 | 0.62 | 2.96 |
| stream | 64 | 17,568 | 3.27 | 159 | 216 | 66,946 | 0.63 | 8.31 | 15 |
| stream | 1,000 | 11,154 | 90 | 117 | 133 | 76,638 | 10 | 54 | 83 |
| stream | 10,000 | 7,212 | 1060 | 1136 | 1360 | 66,920 | 133 | 185 | 211 |

**A new connection per request (`connection: close`)** (req/s; latency in ms):

| Route | Conns | Uni req/s | p50 | p99 | p99.9 | Go req/s | p50 | p99 | p99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| plaintext | 1 | 16,052 | 0.03 | 0.14 | 1.25 | 9,084 | 0.07 | 0.23 | 1.66 |
| plaintext | 64 | 43,055 | 1.46 | 2.38 | 6.07 | 51,068 | 0.82 | 3.55 | 6.72 |
| plaintext | 1,000 | 46,780 | 11 | 1549 | 3144 | 54,731 | 16 | 43 | 62 |
| echo | 1 | 14,152 | 0.04 | 0.15 | 1.66 | 7,808 | 0.09 | 0.35 | 1.41 |
| echo | 64 | 36,280 | 1.67 | 3.17 | 5.08 | 40,214 | 1.22 | 5.82 | 10 |
| echo | 1,000 | 38,617 | 13 | 1930 | 3055 | 38,884 | 24 | 64 | 85 |
| sleep | 1 | 96 | 10 | 11 | 11 | 94 | 11 | 11 | 12 |
| sleep | 64 | 5,869 | 11 | 12 | 13 | 5,724 | 11 | 12 | 13 |
| sleep | 1,000 | 33,344 | 16 | 25 | 29 | 49,044 | 16 | 30 | 36 |
| stream | 1 | 7,658 | 0.10 | 0.31 | 1.46 | 5,324 | 0.14 | 0.44 | 2.12 |
| stream | 64 | 9,185 | 6.47 | 11 | 17 | 34,020 | 1.45 | 7.37 | 13 |
| stream | 1,000 | 10,974 | 48 | 1515 | 3104 | 37,926 | 23 | 73 | 124 |

**TLS, keep-alive** (req/s; latency in ms):

| Route | Conns | Uni req/s | p50 | p99 | p99.9 | Go req/s | p50 | p99 | p99.9 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| plaintext | 1 | 20,098 | 0.05 | 0.11 | 0.93 | 14,906 | 0.06 | 0.28 | 2.64 |
| plaintext | 64 | 66,979 | 0.93 | 2.03 | 18 | 121,149 | 0.34 | 3.78 | 6.71 |
| plaintext | 1,000 | 43,789 | 19 | 332 | 495 | 121,071 | 5.39 | 190 | 405 |
| plaintext | 10,000 | 9,876 | 164 | 2580 | 2667 | 3,452 | 698 | 3711 | 3788 |
| echo | 1 | 16,334 | 0.05 | 26 | 35 | 13,109 | 0.07 | 1.99 | 3.40 |
| echo | 64 | 52,945 | 1.16 | 10 | 22 | 90,891 | 0.48 | 8.08 | 14 |
| echo | 1,000 | 34,894 | 24 | 311 | 441 | 89,376 | 7.53 | 179 | 338 |
| echo | 10,000 | 20,211 | 77 | 1084 | 1474 | 1,783 | 585 | 3822 | 3850 |
| sleep | 1 | 83 | 10 | 70 | 93 | 94 | 11 | 11 | 13 |
| sleep | 64 | 5,713 | 11 | 13 | 27 | 5,836 | 11 | 12 | 15 |
| sleep | 1,000 | 34,021 | 25 | 406 | 570 | 71,804 | 11 | 147 | 356 |
| sleep | 10,000 | 18,822 | 59 | 777 | 1068 | 3,973 | 28 | 1484 | 4036 |
| stream | 1 | 6,968 | 0.11 | 196 | 244 | 7,685 | 0.12 | 0.64 | 2.80 |
| stream | 64 | 12,767 | 4.50 | 156 | 230 | 49,792 | 1.01 | 7.14 | 13 |
| stream | 1,000 | 7,496 | 120 | 478 | 638 | 46,183 | 16 | 231 | 372 |
| stream | 10,000 | 4,148 | 112 | 453 | 559 | 1,199 | 3327 | 3977 | 4088 |

After those two fixes, measured in turns with the build before them (`ab.py`): `close` at
1,000 connections 42,700 req/s with p99 37 ms and p99.9 49 ms (before: 44,100, 1,512 ms and
3,136 ms, clients sending their SYN again after the kernel dropped it); `stream` at 1,000
connections 14,200 req/s (11,100), at 64 19,700 (18,100).

Under TLS at 10,000 connections both servers spend their time in handshakes (2048-bit RSA):
Go's tail reaches 4 s and its rate falls to 1,200 to 4,000 req/s, the Uni server keeps 4,000 to
20,000 req/s with a p99 up to 2.6 s.

The streamed route is the weakest: every response waits on eight timer turns
(`time.sleep(0)` between pieces, in the handler) and its p99 at 64 connections is 150 ms
against Go's 8 ms, where the timers wait their turn behind the ready tasks.

### What was slow, and what changed

`uni build --profile` and `perf record -g` on the server under 64 and 1000 connections showed
(shares of the server's CPU time):

| Hot spot | Before | Fix | After |
|---|---|---|---|
| Two `send()` calls per response, head then body; on loopback each also wakes the client | 38% in `send`, half of it the second call | `Conn.write_parts(head, body)`: one write for a body up to 64 KiB | one `send` per response |
| `malloc` and `free`, with `malloc_consolidate` from every 64 KiB read buffer | 28% | reads go into a per-thread scratch buffer, and only what arrived is copied out; fewer tasks per request (below) | 25% |
| Each request copied six times and passed through four tasks (dispatch, `Next.run`, route_request, the handler), each with a frame of up to 2.7 KiB | `uni_copy_Request` 9.8% | without middleware or CORS the connection calls the router directly; a route without parameters gets the request without another copy; the path is split once, not once per route | 6.5% |
| `poll()` given every waiting descriptor on every turn of the loop, and every deadline scanned | grows with connections: 48k req/s at 1000 connections against 68k at 64 | `epoll` on Linux, registered once per descriptor; deadlines and timers in heaps | 64k at 1000 |
| The accept loop dropped finished connections from its list on every accept: n accepts cost n² | p99 2.6 s at 1000 connections, 1.6 s at 10000 | the list is pruned when it doubles, and when accepting times out | p99 25 ms at 1000 |
| Marking a connection idle and busy: a `Set` insert and remove under the server's mutex, twice per request | about 2% | a field of the connection's entry, set only when it changes | |
| The `date` header worked out from the clock for every response | about 1.5% | kept per connection for the second | |
| With `handler_timeout_ms`, each request raced its handler against a timer through a channel and two more tasks | | a `select` over the handler and `time.sleep` | |

Measured in turns on the same requests (`bench/load/ab.py`, plain text, keep-alive, median of
three 5 s runs):

| Connections | Before | After | p99 before | p99 after |
|---:|---:|---:|---:|---:|
| 64 | 67,700 req/s | 89,400 req/s | 166 ms | 1.5 ms |
| 1,000 | 48,300 | 64,100 | 2,602 ms | 25 ms |
| 10,000 | 32,500 | 53,300 | 227 ms | 313 ms |

What is left: half the server's time is the kernel's TCP loopback path, inside `send`. Of the
rest, the allocator is the largest part. An async call allocates and zeroes a frame that
holds every temporary of the function (2.2 KiB for the router), and glibc consolidates its
fast bins whenever a request is over 1 KiB. Smaller frames, or frames reused from a free
list, are the next step, in code generation rather than in the library.

### Bugs found

- **A TLS server died with SIGPIPE** at the end of its first wrk run: OpenSSL writes with
  `write()`, and a client that closed its connection before reading the whole response
  killed the process (status 141). TLS calls that may write now hold SIGPIPE back.
- **The accept loop's n² cost**, above, delayed new connections by seconds under many
  clients.
- **The listen backlog of 512** overflowed with a new connection per request from 1000
  clients, and the kernel dropped SYNs: p99 1.5 s, p99.9 3.1 s. It is now 4096.

## The http client

`bench/load/client_load.uni` sends POST requests to `/echo` through one `http.Client` from
1000 tasks at once. Each request carries a number only it uses, and checks that its response
echoes it back. A monitor counts the program's open descriptors every 2 ms, so the pool's
`max_per_host` is checked from outside the pool.

| Client | Tasks | Connections | Requests | Wrong | Failed | req/s (Uni server) | req/s (Go server) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Uni `http.Client` | 1,000 | 64 (most open at once: 64) | 50,000 | 0 | 0 | 45,100 | 39,300 |
| Go `net/http` | 1,000 | 64 | 50,000 | 0 | 0 | 33,900 | 27,700 |
| Uni, `max_per_host: 8` | 200 | 8 (most open: 8) | 20,000 | 0 | 0 | 33,500 | |
| Uni, `max_per_host: 16` | 16 | 16 (most open: 16) | 20,000 | 0 | 0 | 43,100 | |

No response went to the wrong request, the pool never opened more connections than it may,
and it kept up with Go's client. (Medians of two runs taken while a soak test ran beside
them, so lower than on an idle machine.)

## The database pools

`bench/load/db_load.uni`, run by `bench/load/db_load.py`, puts PostgreSQL 16, MariaDB 10.11
and Redis 7 through their pools (16 connections each):

| | PostgreSQL | MariaDB | Redis |
|---|---:|---:|---:|
| 64 tasks x 200 statements, answers checked | 47,900 statements/s, 0 wrong | 29,100/s, 0 wrong | 97,700 commands/s (SET then GET), 0 wrong |
| The same, 16 tasks for 20 s (the restart test before the kill) | 59,000/s | 29,600/s | 63,500 SET+GET pairs/s |
| Baseline, 16 connections | pgbench (libpq, extended protocol, `select $1::bigint`): 96,600/s | mariadb-slap (`select 1`): 322,600/s | redis-benchmark: 112,000 SET/s, 113,000 GET/s |
| 32 tasks x 50 transfers in transactions | 10,500 commits/s, total kept | 4,900/s, total kept | MULTI/EXEC: 1,600 in 15 ms, total kept |
| 400 statements cancelled mid-flight, then 200 more | 200 ok; 1 server connection left | 200 ok; 1 left | 200 ok; 16 left (the pool's limit) |
| A statement past `query_timeout_ms` (300 ms) | timeout error at 302 ms (the server cancels it, SQLSTATE 57014); the pool goes on | at 301 ms (KILL QUERY, error 1317) | at 300 ms |

The pools run on the one event-loop thread, so their rates are a single core's against the
baselines' C clients on several (pgbench used two threads; redis-benchmark and mariadb-slap
one connection per thread or event). A cancelled statement's connection is closed rather than
given back, since its reply may still be on the way; that is why one PostgreSQL or MariaDB
connection is left after the cancellations.

Each statement asks for a number only its task uses and checks the answer, so a reply handed
to the wrong task would show. Transactions move money between 20 accounts and the total must
not change; the rows are locked in order of their ids, so none deadlock. 400 statements are
cancelled at random points while they run (`pg_sleep`, `SLEEP`, `BLPOP`), after which 200
more must all succeed and the server must see no more connections than the pool may hold. A
statement past `query_timeout_ms` (300 ms) must fail with a timeout at 300 ms, and the pool
must go on.

**Server restarts.** For 20 s, 16 tasks run statements without a break while the server is
killed with SIGKILL at 5 s and started again at 10 s:

| | Statements | Failed | Wrong | Slowest statement | After the restart |
|---|---:|---:|---:|---:|---|
| PostgreSQL | 896,000 | 1,600 (the 5 s it was down) | 0 | 20 ms | all succeed within a second |
| MariaDB | 429,000 | 1,618 | 0 | 9 ms | all succeed within a second |
| Redis | 956,000 | 1,600 | 0 | 6 ms | all succeed within a second |

While a server is down every statement fails at once with an error (connection refused), none
hangs, and the program never crashed. The first statement on each stale pooled connection
after the restart is tried again on a new one (PostgreSQL once, Redis per connection), so the
pools heal without the program doing anything.

### Bug found

**A Redis command that ran out of time was sent again** on every other kept connection, up to
the pool's size: a 300 ms limit took 5 s, and an `INCR` could run 16 times. The retry is meant
for connections the server closed while they sat in the pool; it no longer follows a time
limit (compiler/tests/programs/redis_timeout_no_retry.uni).

## Soak tests

`bench/load/soak.py` keeps a server under steady load and samples, every 5 s, its resident
memory, open descriptors and threads from `/proc`, and what the event loop holds, which a
program reports with `UNI_RUNTIME_STATS=FILE` in its environment: live tasks, timers, waiting
socket operations and their deadlines, queued jobs. The load cycles through every route, and
every 50th request closes its connection, so connections come and go too. After the load the
server must come back to exactly where it was when idle.

**The http server, 30 minutes** at 32 connections: 19,507,000 requests (10,800/s), no errors.

| Minute | 0 | 1 | 5 | 10 | 15 | 20 | 25 | 30 | idle after |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Resident memory (KB) | 3,232 | 3,264 | 3,268 | 3,272 | 3,272 | 3,272 | 3,272 | 3,272 | 3,272 |
| Open descriptors | 41 | 41 | 41 | 40 | 41 | 41 | 41 | 41 | 9 |
| Live tasks | 173 | 146 | 147 | 149 | 144 | 148 | 159 | 181 | 7 |
| Timers | 28 | 28 | 28 | 31 | 28 | 11 | 32 | 32 | 0 |

Memory rose by 40 KB in the first five minutes as the allocator settled and then not at all
(0 KB an hour over the last 25 minutes); one thread throughout; descriptors, tasks and timers
went back to their idle values (9, 7, 0) when the load stopped.

**The database service, 30 minutes** (`bench/load/db_server.uni`: each request runs a
statement through a PostgreSQL, MariaDB or Redis pool, or a PostgreSQL transaction, and answers
with JSON; `handler_timeout_ms: 5000`) at 16 connections: 25,834,000 requests (14,350/s), no
errors.

| Minute | 0 | 1 | 5 | 10 | 15 | 20 | 25 | 30 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Resident memory (KB) | 4,116 | 4,124 | 4,128 | 4,124 | 4,124 | 4,128 | 4,120 | 4,124 |
| Open descriptors | 53 | 55 | 55 | 55 | 55 | 55 | 55 | 55 |
| Threads | 5 | 5 | 5 | 5 | 5 | 5 | 5 | 5 |
| Live tasks | 249 | 210 | 264 | 321 | 210 | 264 | 255 | 275 |

Flat from the first minute. After the load the tasks, timers and waits went back to their idle
values; the descriptors stayed 27 above, the pools' connections, which they keep for
`idle_timeout_ms`. The four threads beside the loop are the worker pool, started by the first
name lookup.

**Under the sanitizers** (90 s each of the same load): `--sanitize=address` reported nothing,
LeakSanitizer included at the graceful exit (memory stays at ASan's quarantine size, 417 MB,
from the first minute); `--sanitize=thread` reported nothing. The database service the same way (90 s each): nothing reported by either.

### Leaks found

The soak's check that a server comes back to idle found that **the accept loop held finished
connection tasks** until its list doubled, so a server that went quiet after a burst kept
their frames. It now also prunes when accepting times out.

`compiler/tests/programs/timer_cancel_frees.uni` covers a leak found by reading the timer code
while profiling: **a cancelled `time.sleep` stayed in the timer heap until its deadline**. A
server with `handler_timeout_ms` races each request against a timer and cancels it; at 30 s
and 50,000 requests a second that held 1.5 million dead timers (about 300 MB). Cancelled
timers now leave the heap at once.

## The async runtime under stress

`bench/load/stress.uni` (`python3 bench/load/stress.py`), full size:

| Part | Result (median of three runs) | Check |
|---|---|---|
| 100,000 tasks at once, each sleeping 50 to 150 ms | started in 9 ms, all done in 178 ms; 224 bytes per task waiting on a timer (frame, timer and handle) | every result arrived |
| 1,000,000 timers with deadlines over 500 ms | all fired in 1.32 s | in deadline order |
| 100,000 spawned jobs (a short computation each) | 712 ms, 140,000 jobs/s | every result right |
| 100 producer and 100 consumer tasks, one channel, 1,000,000 messages | 132 ms, 7.6 million messages/s | each arrived exactly once |
| 8 spawned producers and 8 spawned consumers (blocking receives), 1,000,000 messages | 199 to 618 ms, 1.6 to 5 million messages/s | each arrived exactly once |
| 5 rounds of 100,000 tasks cancelled while waiting on a timer or a channel | 0.9 to 1.25 s; memory no higher than the parts before | the channel still delivers |
| A 20 ms timer beside two tasks handing 2,000,000 values back and forth | fired 0 ms late; the pair took 0.69 s | on time |

Memory per task is what an async call costs: its frame (all its locals and temporaries), the
task header, and here a timer, which is itself a small task. The many-thread channel case
varies most from run to run, as it depends on how the other jobs on the machine let the eight
threads in.

### Bugs found

- **Spawned jobs that wait on each other hung the program.** The worker pool has one thread
  per core; eight consumers blocking in `receive_blocking` took all four, and the producers
  spawned after them never ran. A worker that waits on another job (a blocking receive, or
  `wait()`) is now counted, and when every worker waits so while jobs are queued, the pool
  starts one more thread (compiler/tests/programs/spawn_waiting_jobs.uni).
  A job reading a pipe or a socket was missed: one that read a child's output for as long as the
  child ran held its thread uncounted, and once the other workers waited on channels nothing
  spawned after it ran. Such a wait now counts once it has lasted 100 ms
  (spawn_waiting_reads.uni). Short waits don't, so the pool stays at one thread per core for
  them: on 4 cores, 400 requests of 50 ms from as many jobs still went 4 at a time, while 200 of
  300 ms reached 18 at once and took 5.5 s instead of 15.1 s.
  So were sleeps, waits for a child process and waits for a lock (spawn_waiting_long.uni): on 4
  cores a job behind eight that slept for 1.5 s started after 3 s, and now after 0.5 s; and a job
  that held a `Mutex` while it waited for one still queued, with others waiting for the `Mutex`,
  hung the program. A lock counts at once, since another job must give it back. For the rest the
  100 ms are the job's in all, not each wait's: a job that sleeps for 10 ms again and again, or
  reads a stream piece by piece, holds its thread as long as one that waits once.
- **Threads the pool grew by were kept** until the program ended: 200 jobs that waited at once
  left 201 threads. Beyond one per core, a thread now ends after 2 seconds without a job.
- **A send to a waiting receiver on the event loop's own thread** took the global lock and
  wrote a byte to the wake pipe, as a send from another thread must. It now goes on a list of
  the loop's own: two tasks handing 2,000,000 values back and forth took 0.38 s instead of 1.19 s, measured in turns.
- **Fairness.** The loop looked at timers and sockets only when no task was ready. A first
  version of the fast path above made the receiver ready inside `send`, so two tasks handing
  values back and forth never let the ready queue empty, and a timer beside them never fired
  (compiler/tests/programs/async_busy_pair_fairness.uni). Such receives now wait on the loop's
  own list until the ready queue is empty, and the loop also looks at timers and sockets,
  without waiting, after every 256 tasks it runs. A single task that
  computes without ever reaching an `await` still holds the loop, as in any cooperative
  scheduler: put such work in `spawn`.

## Reproducing

```
cd compiler && cargo build --release && cd ..
sudo apt-get install -y wrk                 # and Go for the baselines

python3 bench/load/http_bench.py            # the server tables; --quick for one short run each
python3 bench/load/ab.py OLD NEW --conns 64,1000,10000   # two builds in turns

go build -o bench/load/work/client-go ./bench/load/go/client
uni build --release bench/load/client_load.uni -o bench/load/work/client_load
bench/load/work/client_load http://127.0.0.1:18080 50000 1000 64

sudo python3 bench/load/db_load.py          # starts PostgreSQL, Redis, MariaDB (bench/load/dbs.sh)

python3 bench/load/soak.py --server http --duration 1800
python3 bench/load/soak.py --server db --duration 1800      # after: sh bench/load/dbs.sh start
python3 bench/load/soak.py --server http --duration 90 --sanitize address
python3 bench/load/stress.py
```

CI runs the short version on Linux: `python3 bench/load/soak.py --smoke` (30 s of load, then
the return to idle), the same with `--sanitize address`, and `python3 bench/load/stress.py
--quick`.

Profiling a server under load (see [the profiling guide](guide/profiling.md)):

```
uni build --profile bench/load/server.uni -o server && ./server 18080 &
wrk -t2 -c64 -d30s http://127.0.0.1:18080/plaintext &
perf record -e cpu-clock -g -p $(pgrep -f 'server 18080') -- sleep 10
perf report --no-children --sort sym
```

## Still open

- The allocator's share of a request (above): smaller async frames, or a free list for them.
- The worker pool does not see every wait: a job blocked on a slow file system, in a host name
  lookup or in a C function that waits still holds its thread uncounted.
- macOS still waits with `poll()`; `kqueue` would do there what `epoll` does on Linux.
- The MariaDB driver reaches a tenth of `mariadb-slap`'s rate on `select 1`: worth profiling.
