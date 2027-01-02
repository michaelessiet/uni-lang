#!/bin/sh
# Writes compiler/src/android_tls_dex.h: UniTls.java, compiled for Android, as a C array that
# android_app.c loads. It is kept in the repository so that building an app needs no Java
# compiler. On Debian and Ubuntu it takes a JDK, dalvik-exchange and libandroid-23-java (Android
# 6's classes, so nothing newer can be used without looking for it first):
#
#     sh compiler/src/android/make_dex.sh [OUT]
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../android_tls_dex.h}
jar=${ANDROID_JAR:-/usr/lib/android-sdk/platforms/android-23/android.jar}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/classes" "$tmp/newer" "$tmp/javax/net/ssl"
# Android 7's, which every Android the apps run on has: declared, to compile against.
cat > "$tmp/javax/net/ssl/X509ExtendedTrustManager.java" <<'J'
package javax.net.ssl;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
public abstract class X509ExtendedTrustManager implements X509TrustManager {
    public abstract void checkClientTrusted(X509Certificate[] c, String a, java.net.Socket s) throws CertificateException;
    public abstract void checkServerTrusted(X509Certificate[] c, String a, java.net.Socket s) throws CertificateException;
    public abstract void checkClientTrusted(X509Certificate[] c, String a, SSLEngine e) throws CertificateException;
    public abstract void checkServerTrusted(X509Certificate[] c, String a, SSLEngine e) throws CertificateException;
}
J
javac -Xlint:-options -source 8 -target 8 -g:none -bootclasspath "$jar" -d "$tmp/newer" "$tmp/javax/net/ssl/X509ExtendedTrustManager.java"
javac -Xlint:-options -source 8 -target 8 -g:none -bootclasspath "$tmp/newer:$jar" -d "$tmp/classes" "$here/dev/uni/net/UniTls.java"
dalvik-exchange --dex --output="$tmp/classes.dex" "$tmp/classes"
{
    echo "/* compiler/src/android/dev/uni/net/UniTls.java compiled for Android: written by"
    echo " * compiler/src/android/make_dex.sh. Do not edit. */"
    echo "static const unsigned char uni_android_tls_dex[] = {"
    od -An -v -tu1 -w20 "$tmp/classes.dex" | sed 's/^ *//; s/  */,/g; s/$/,/; s/^/    /'
    echo "};"
} > "$out"
