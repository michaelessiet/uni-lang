A self-signed certificate for localhost and 127.0.0.1, for the TLS tests only. Generated with:

    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -keyout key.pem \
      -out cert.pem -days 36500 -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"

Tests trust it through `SSL_CERT_FILE=compiler/tests/tls/cert.pem`.
