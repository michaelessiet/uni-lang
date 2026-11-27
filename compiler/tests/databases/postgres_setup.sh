#!/bin/sh
# Makes a throwaway PostgreSQL cluster for compiler/tests/databases.rs, run as root: a user for
# each way of signing in (trust, SCRAM-SHA-256, MD5, cleartext), one that must use TLS, and the
# test certificate of compiler/tests/tls. Then run the tests with the two lines it prints.
#
#   sh compiler/tests/databases/postgres_setup.sh
#   UNI_TEST_POSTGRES_URL=... UNI_TEST_POSTGRES_LOGINS=... cargo test --release --test databases
#
# PG_BIN names the server's programs (default /usr/lib/postgresql/16/bin), PG_DIR the folder
# for the cluster (default /tmp/uni-pgtest) and PG_PORT its port (default 55432). Running it
# again starts afresh.
set -e
BIN=${PG_BIN:-/usr/lib/postgresql/16/bin}
DIR=${PG_DIR:-/tmp/uni-pgtest}
PORT=${PG_PORT:-55432}
TLS=$(cd "$(dirname "$0")/../tls" && pwd)
if [ -f "$DIR/data/postmaster.pid" ]; then
    runuser -u postgres -- "$BIN/pg_ctl" -D "$DIR/data" -m fast stop >/dev/null || true
fi
rm -rf "$DIR"
mkdir -p "$DIR"
cp "$TLS/cert.pem" "$TLS/key.pem" "$DIR/"
chown -R postgres:postgres "$DIR"
chmod 600 "$DIR/key.pem"
runuser -u postgres -- "$BIN/initdb" -D "$DIR/data" -U postgres --auth=trust -E UTF8 --locale=C >/dev/null
cat >> "$DIR/data/postgresql.conf" <<EOF
port = $PORT
listen_addresses = '127.0.0.1'
unix_socket_directories = '$DIR'
ssl = on
ssl_cert_file = '$DIR/cert.pem'
ssl_key_file = '$DIR/key.pem'
password_encryption = 'scram-sha-256'
EOF
cat > "$DIR/data/pg_hba.conf" <<EOF
local all all trust
hostnossl all uni_ssl 127.0.0.1/32 reject
host all uni_scram 127.0.0.1/32 scram-sha-256
host all uni_utf8 127.0.0.1/32 scram-sha-256
host all uni_ssl 127.0.0.1/32 scram-sha-256
host all uni_md5 127.0.0.1/32 md5
host all uni_plain 127.0.0.1/32 password
host all all 127.0.0.1/32 trust
EOF
runuser -u postgres -- "$BIN/pg_ctl" -D "$DIR/data" -l "$DIR/log" -w start >/dev/null
sql() {
    runuser -u postgres -- "$BIN/psql" -h "$DIR" -p "$PORT" -U postgres -q -v ON_ERROR_STOP=1 "$@"
}
sql -c "create database unitest"
sql -c "create user uni_scram password 'pencil'"
sql -c "create user uni_ssl password 'pencil'"
sql -c "create user uni_utf8 password 'pässwörd'"
sql -c "create user uni_plain password 'plain pass'"
sql -c "set password_encryption = 'md5'; create user uni_md5 password 'md5 pass'"
sql -c "create user uni_trust"
sql -d unitest -c "grant all on schema public to public"
echo "UNI_TEST_POSTGRES_URL=postgres://postgres@127.0.0.1:$PORT/unitest"
echo "UNI_TEST_POSTGRES_LOGINS=127.0.0.1:$PORT"
