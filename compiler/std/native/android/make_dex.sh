#!/bin/sh
# Writes compiler/std/native/ui_android_dex.h: UniInput.java and UniSpoken.java, compiled for
# Android, as a C array that ui_android.c loads. It is kept in the repository so that building an app needs no Java
# compiler. On Debian and Ubuntu it takes a JDK, dalvik-exchange and libandroid-23-java (Android
# 6's classes, so nothing newer can be used without looking for it first):
#
#     sh compiler/std/native/android/make_dex.sh [OUT]
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../ui_android_dex.h}
jar=${ANDROID_JAR:-/usr/lib/android-sdk/platforms/android-23/android.jar}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/classes"
javac -Xlint:-options -source 8 -target 8 -g:none -bootclasspath "$jar" -d "$tmp/classes" "$here"/dev/uni/ui/*.java
dalvik-exchange --dex --output="$tmp/classes.dex" "$tmp/classes"
{
    echo "/* compiler/std/native/android/dev/uni/ui/*.java compiled for Android: written by"
    echo " * compiler/std/native/android/make_dex.sh. Do not edit. */"
    echo "static const unsigned char uni_android_dex[] = {"
    od -An -v -tu1 -w20 "$tmp/classes.dex" | sed 's/^ *//; s/  */,/g; s/$/,/; s/^/    /'
    echo "};"
} > "$out"
