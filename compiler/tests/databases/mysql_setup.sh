#!/bin/sh
# Makes a throwaway MySQL 8 server for compiler/tests/databases.rs, run as root: a user for
# caching_sha2_password (MySQL 8's default), one that must use TLS, one for
# mysql_native_password, and the certificates MySQL makes for itself. Then run the tests with
# the two lines it prints.
#
#   sh compiler/tests/databases/mysql_setup.sh
#   UNI_TEST_MYSQL_URL=... UNI_TEST_MYSQL_MORE_URLS=... cargo test --release --test databases
#
# MYSQL_BASE names the folder MySQL is installed in (default /usr, for /usr/sbin/mysqld),
# MYSQL_DIR the folder for the server (default /tmp/uni-mysqltest) and MYSQL_PORT its port
# (default 33306). Running it again starts afresh. The server program is copied into the
# folder, so that an AppArmor profile for /usr/sbin/mysqld does not keep it out of it.
#
# The test logs in as `uni` without TLS first, while the server has no cached password hash,
# so that login goes through RSA; `uni_tls` sends its password over TLS.
set -e
BASE=${MYSQL_BASE:-/usr}
DIR=${MYSQL_DIR:-/tmp/uni-mysqltest}
PORT=${MYSQL_PORT:-33306}
if [ -f "$DIR/mysqld.pid" ]; then
    PID=$(cat "$DIR/mysqld.pid")
    kill "$PID" 2>/dev/null || true
    for _ in $(seq 1 60); do
        kill -0 "$PID" 2>/dev/null || break
        sleep 1
    done
fi
rm -rf "$DIR"
mkdir -p "$DIR"
cp "$BASE/sbin/mysqld" "$DIR/mysqld"
set -- --no-defaults --basedir="$BASE" --lc-messages-dir="$BASE/share/mysql" --datadir="$DIR/data" --user=root
"$DIR/mysqld" "$@" --initialize-insecure --log-error="$DIR/init.log"
"$DIR/mysqld" "$@" --port="$PORT" --bind-address=127.0.0.1 --socket="$DIR/mysqld.sock" --mysqlx=OFF \
    --secure-file-priv= --log-error="$DIR/mysqld.log" --pid-file="$DIR/mysqld.pid" --daemonize >/dev/null
for _ in $(seq 1 60); do
    [ -S "$DIR/mysqld.sock" ] && break
    sleep 1
done
"$BASE/bin/mysql" --no-defaults --socket="$DIR/mysqld.sock" -uroot <<'EOF'
CREATE DATABASE unitest CHARACTER SET utf8mb4;
CREATE USER 'uni'@'%' IDENTIFIED WITH caching_sha2_password BY 'secret';
CREATE USER 'uni_tls'@'%' IDENTIFIED WITH caching_sha2_password BY 'secret' REQUIRE SSL;
CREATE USER 'uni_native'@'%' IDENTIFIED WITH mysql_native_password BY 'secret';
GRANT ALL ON unitest.* TO 'uni'@'%';
GRANT ALL ON unitest.* TO 'uni_tls'@'%';
GRANT ALL ON unitest.* TO 'uni_native'@'%';
EOF
echo "UNI_TEST_MYSQL_URL=mysql://uni:secret@127.0.0.1:$PORT/unitest?ssl-mode=disabled"
echo "UNI_TEST_MYSQL_MORE_URLS=mysql://uni_tls:secret@127.0.0.1:$PORT/unitest?ssl-mode=required mysql://uni_native:secret@127.0.0.1:$PORT/unitest mysql://uni:secret@127.0.0.1:$PORT/unitest?ssl-mode=required"
