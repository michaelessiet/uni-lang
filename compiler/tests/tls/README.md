A self-signed certificate for localhost and 127.0.0.1, for the TLS tests only. Generated with:

    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -keyout key.pem \
      -out cert.pem -days 36500 -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"

Tests trust it through `SSL_CERT_FILE=compiler/tests/tls/cert.pem`.

An RSA key pair for the `mysql` tests, which send a password encrypted with a server's public
key; `rsa_public_pkcs1.pem` is the same public key in the PKCS #1 form. Generated with:

    openssl genrsa -out rsa_key.pem 2048
    openssl rsa -in rsa_key.pem -pubout -out rsa_public.pem
    openssl rsa -in rsa_key.pem -RSAPublicKey_out -out rsa_public_pkcs1.pem
