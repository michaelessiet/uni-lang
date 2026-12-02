#!/bin/sh
# Throwaway PostgreSQL, Redis and MariaDB servers for bench/load/db_load.uni and the db soak,
# each of which can be stopped and started again mid-run. Run as root.
#
#   sh bench/load/dbs.sh start [pg|redis|maria|all]
#   sh bench/load/dbs.sh stop  [pg|redis|maria|all]
#   sh bench/load/dbs.sh kill  [pg|redis|maria]       # SIGKILL, as a crash would
#   sh bench/load/dbs.sh urls                         # the URLs to use
#
# DB_DIR is the folder for the servers (default bench/load/work/db); PG_PORT, REDIS_PORT and
# MARIA_PORT their ports (55711, 6711, 33711). PG_BIN names PostgreSQL's programs (default
# /usr/lib/postgresql/16/bin).
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
DIR=${DB_DIR:-$HERE/work/db}
PG_BIN=${PG_BIN:-/usr/lib/postgresql/16/bin}
PG_PORT=${PG_PORT:-55711}
REDIS_PORT=${REDIS_PORT:-6711}
MARIA_PORT=${MARIA_PORT:-33711}
what=${2:-all}

pg_start() {
    if [ ! -d "$DIR/pg/data" ]; then
        mkdir -p "$DIR/pg"
        chown -R postgres:postgres "$DIR/pg"
        runuser -u postgres -- "$PG_BIN/initdb" -D "$DIR/pg/data" -U postgres --auth=trust -E UTF8 --locale=C >/dev/null
        cat >> "$DIR/pg/data/postgresql.conf" <<EOF
port = $PG_PORT
listen_addresses = '127.0.0.1'
unix_socket_directories = '$DIR/pg'
max_connections = 300
fsync = off
synchronous_commit = off
EOF
    fi
    if ! runuser -u postgres -- "$PG_BIN/pg_ctl" -D "$DIR/pg/data" status >/dev/null 2>&1; then
        runuser -u postgres -- "$PG_BIN/pg_ctl" -D "$DIR/pg/data" -l "$DIR/pg/log" -w start >/dev/null
    fi
    runuser -u postgres -- "$PG_BIN/psql" -h "$DIR/pg" -p "$PG_PORT" -U postgres -qtc \
        "select 1 from pg_database where datname = 'bench'" | grep -q 1 ||
        runuser -u postgres -- "$PG_BIN/psql" -h "$DIR/pg" -p "$PG_PORT" -U postgres -qc "create database bench"
}
pg_stop() { runuser -u postgres -- "$PG_BIN/pg_ctl" -D "$DIR/pg/data" -m immediate stop >/dev/null 2>&1 || true; }
pg_kill() { [ -f "$DIR/pg/data/postmaster.pid" ] && kill -9 "$(head -1 "$DIR/pg/data/postmaster.pid")" || true; }

redis_start() {
    redis-cli -p "$REDIS_PORT" ping >/dev/null 2>&1 && return
    mkdir -p "$DIR/redis"
    redis-server --port "$REDIS_PORT" --bind 127.0.0.1 --save "" --appendonly no --daemonize yes \
        --pidfile "$DIR/redis/redis.pid" --logfile "$DIR/redis/log" --dir "$DIR/redis" >/dev/null
    for _ in $(seq 1 50); do redis-cli -p "$REDIS_PORT" ping >/dev/null 2>&1 && return; sleep 0.1; done
}
redis_stop() { redis-cli -p "$REDIS_PORT" shutdown nosave >/dev/null 2>&1 || true; }
redis_kill() { [ -f "$DIR/redis/redis.pid" ] && kill -9 "$(cat "$DIR/redis/redis.pid")" 2>/dev/null || true; }

maria_start() {
    [ -f "$DIR/maria/mysqld.pid" ] && kill -0 "$(cat "$DIR/maria/mysqld.pid")" 2>/dev/null && return
    if [ ! -d "$DIR/maria/data" ]; then
        mkdir -p "$DIR/maria"
        mariadb-install-db --no-defaults --datadir="$DIR/maria/data" --user=root --auth-root-authentication-method=normal >/dev/null
        FIRST=1
    fi
    mariadbd --no-defaults --datadir="$DIR/maria/data" --user=root --port="$MARIA_PORT" --bind-address=127.0.0.1 \
        --socket="$DIR/maria/mysqld.sock" --pid-file="$DIR/maria/mysqld.pid" --log-error="$DIR/maria/log" \
        --max-connections=300 --innodb-flush-log-at-trx-commit=0 >/dev/null 2>&1 &
    for _ in $(seq 1 100); do [ -S "$DIR/maria/mysqld.sock" ] && break; sleep 0.1; done
    if [ -n "$FIRST" ]; then
        mariadb --no-defaults --socket="$DIR/maria/mysqld.sock" -uroot <<'EOF'
DELETE FROM mysql.user WHERE User = '';
FLUSH PRIVILEGES;
CREATE DATABASE IF NOT EXISTS bench CHARACTER SET utf8mb4;
CREATE USER IF NOT EXISTS 'bench'@'%' IDENTIFIED BY 'secret';
CREATE USER IF NOT EXISTS 'bench'@'localhost' IDENTIFIED BY 'secret';
GRANT ALL ON bench.* TO 'bench'@'%';
GRANT ALL ON bench.* TO 'bench'@'localhost';
EOF
    fi
}
maria_stop() {
    [ -f "$DIR/maria/mysqld.pid" ] || return 0
    PID=$(cat "$DIR/maria/mysqld.pid")
    kill "$PID" 2>/dev/null || true
    for _ in $(seq 1 100); do kill -0 "$PID" 2>/dev/null || return 0; sleep 0.1; done
}
maria_kill() { [ -f "$DIR/maria/mysqld.pid" ] && kill -9 "$(cat "$DIR/maria/mysqld.pid")" 2>/dev/null || true; }

each() {
    case "$what" in
    all) for s in pg redis maria; do "${s}_$1"; done ;;
    pg | redis | maria) "${what}_$1" ;;
    *) echo "unknown server: $what" >&2; exit 2 ;;
    esac
}

case "$1" in
start) each start ;;
stop) each stop ;;
kill) each kill ;;
urls)
    echo "postgres://postgres@127.0.0.1:$PG_PORT/bench"
    echo "redis://127.0.0.1:$REDIS_PORT"
    echo "mysql://bench:secret@127.0.0.1:$MARIA_PORT/bench"
    ;;
*) sed -n '2,12p' "$0"; exit 2 ;;
esac
