# 0029: PostgreSQL sends a password in clear or as MD5 only over TLS, and SCRAM needs the server's proof

- Status: accepted
- Date: 2026-12-10
- Changes: `std postgres` (`Config.password_without_tls`, the URL option of the same name,
  signing in); docs/std/postgres.md, Signing in; the pull request that adds this record

## Context

`postgres` is stable (decision 0009), and its default `sslmode` is `prefer`, as in libpq: TLS
when the server offers it, plain TCP when it does not. Whoever answers on the way can say "no
TLS" and then ask for the password in clear text (authentication code 3) or as MD5 (code 5),
and the client sent it: the clear password itself, or an MD5 hash that is enough to sign in
with on its own and can be guessed at offline. The same went for `sslmode=disable`, where
nothing at all says the server is the real one.

SCRAM-SHA-256 never sends the password, and its last message, the server's signature, proves
that the server knows it. But the client took the login as done when the server said
"AuthenticationOk" (code 0) even without that last message, so someone pretending to be the
server could skip it.

## Decision

- **No password in clear or as MD5 without TLS.** On a connection without TLS, a server that
  asks for one of them is refused with an error that says why and what to do. Over TLS they are
  sent as before.
- **An explicit way back.** `Config.password_without_tls` (`password_without_tls=true` in a
  URL or in `key=value` words), false by default, sends them anyway, for a network the program
  trusts, such as loopback or a container network of its own.
- **SCRAM must be finished.** Once SCRAM has begun, AuthenticationOk before a server signature
  that checks out is an error: "the server ended the SCRAM login without proving that it knows
  the password".

## Alternatives

- **Only under `prefer`.** `disable` asks for no TLS, so a password there could be taken as
  wanted. But nothing then proves who the server is either, and MySQL's client already refuses
  its clear-text plugin without TLS in every mode; one rule is easier to state.
- **libpq's `require_auth`.** It lists the methods allowed (`require_auth=scram-sha-256`) and
  is more general, but it leaves the unsafe default in place, which is the problem.
- **Defaulting `sslmode` to `require`.** It protects everything, MD5 and clear text too, but
  breaks every connection to a server without TLS, the usual local and test setup, where SCRAM
  alone is safe enough.

## Consequences

- A program that signs in with MD5 or a clear password to a server without TLS (or with
  `sslmode=disable`) now fails to connect until it sets `password_without_tls=true` or moves the
  server to SCRAM or TLS. PostgreSQL 14 and later use SCRAM by default.
- The server can still offer no password at all (`trust`) to a client that has one; only
  channel binding or certificates prove the server then, and they are not supported yet.
