#!/bin/sh
# Build libkopuz_mobile_spike.so for aarch64-linux-android and package it as
# build/kopuz-gpui-spike.apk: aapt2 link, the .so stored uncompressed, zipalign -P 16,
# apksigner with build/debug.keystore (made on the first run).
#
# usage: scripts/build-apk.sh [--release | --debug] [--package-only] [--app spike | kopuz]
#   --debug         debug profile (default: release); the APK is also marked debuggable
#   --package-only  skip cargo; package the .so already in target/aarch64-linux-android/<profile>/
#                   (or the one SPIKE_SO names)
#   --app kopuz     the real kopuz GPUI app (package kopuz-android, libkopuz_android.so,
#                   android/kopuz-app/AndroidManifest.xml) as build/kopuz-gpui-app.apk;
#                   default: the spike (kopuz-mobile-spike) as build/kopuz-gpui-spike.apk
#
# The kopuz app takes the workspace version, with the versionCode the legacy app packed from it,
# so it updates a legacy install, and the legacy app's logo as its launcher icon. A nightly
# version builds Kopuz Nightly (moe.kopuz.kopuz.nightly), which installs beside it. It is
# signed with KOPUZ_ANDROID_KEYSTORE (KOPUZ_ANDROID_KEYSTORE_PASSWORD, KOPUZ_ANDROID_KEY_ALIAS,
# KOPUZ_ANDROID_KEY_PASSWORD, which defaults to the store password) when that is set, and with
# build/debug.keystore otherwise.
#
# An app with a java/ directory gets classes.dex: its Java, the Kotlin its kotlin-sources.txt lists
# (repo-relative: player's media session, playback service and sign-in WebView, a stand-in
# for its activity, and a test copy of its rustls-platform-verifier classes that accepts an
# undetermined revocation status), its res/ as moe.kopuz.kopuz.R, and the kotlin-stdlib they need (KOTLIN_STDLIB, else
# 2.0.21 from Maven Central kept in build/, else the Gradle cache's oldest). kotlinc comes from PATH,
# else from `nix shell nixpkgs#kotlin`.
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
SPIKE_DIR=$(dirname -- "$SCRIPT_DIR")
. "$SCRIPT_DIR/kopuz-dir.sh"
. "$SCRIPT_DIR/env.sh"

profile=release
package_only=0
fdroid=0
app=spike
while [ $# -gt 0 ]; do
    case $1 in
        --release) profile=release ;;
        --debug) profile=debug ;;
        --package-only) package_only=1 ;;
        --fdroid) fdroid=1 ;;
        --app) shift; app=${1:-} ;;
        --app=*) app=${1#--app=} ;;
        -h | --help) sed -n '2,25p' "$0"; exit 0 ;;
        *) echo "build-apk.sh: unknown argument $1" >&2; exit 2 ;;
    esac
    shift
done

case $app in
    spike)
        CRATE=kopuz-mobile-spike
        LIB=libkopuz_mobile_spike.so
        NAME=kopuz-gpui-spike
        ANDROID_DIR="$SPIKE_DIR/android"
        ;;
    kopuz)
        CRATE=kopuz-android
        LIB=libkopuz_android.so
        NAME=kopuz-gpui-app
        ANDROID_DIR="$SPIKE_DIR/android/kopuz-app"
        ;;
    *) echo "build-apk.sh: unknown app '$app' (spike or kopuz)" >&2; exit 2 ;;
esac

BUILD="$SPIKE_DIR/build"
SO="${SPIKE_SO:-$SPIKE_DIR/target/$RUST_TARGET/$profile/$LIB}"
APK="$BUILD/$NAME.apk"
if [ "$fdroid" = 1 ]; then
    if [ "$app:$profile:$package_only" != kopuz:release:0 ] || [ -n "${SPIKE_SO:-}" ]; then
        echo "build-apk.sh: --fdroid requires a full Kopuz release build" >&2
        exit 2
    fi
    : "${KOTLIN_STDLIB:?set KOTLIN_STDLIB to the bundled kotlin-stdlib.jar}"
    [ -s "$KOTLIN_STDLIB" ] && command -v kotlinc >/dev/null || exit 1
    export KOPUZ_FDROID=1 CARGO_NET_OFFLINE=true
    APK="$BUILD/$NAME-fdroid.apk"
fi
STAGE="$BUILD/apk-stage-$NAME"
UNSIGNED="$BUILD/$NAME.unsigned.apk"
ALIGNED="$BUILD/$NAME.aligned.apk"
KEYSTORE="$BUILD/debug.keystore"

mkdir -p "$BUILD"
# build/ holds the keystore and outputs; keep all of it out of git.
[ -f "$BUILD/.gitignore" ] || printf '*\n' >"$BUILD/.gitignore"

if [ "$package_only" = 0 ]; then
    echo "== cargo build -p $CRATE --target $RUST_TARGET ($profile)"
    cd "$SPIKE_DIR"
    if [ "$fdroid" = 1 ]; then
        cargo build -p "$CRATE" --target "$RUST_TARGET" --lib --release --frozen
    elif [ "$profile" = release ]; then
        cargo build -p "$CRATE" --target "$RUST_TARGET" --lib --release
    else
        cargo build -p "$CRATE" --target "$RUST_TARGET" --lib
    fi
fi
[ -f "$SO" ] || { echo "build-apk.sh: no $SO; build it first (drop --package-only)" >&2; exit 1; }

# The ELF LOAD segments must be 16 KB aligned for 16 KB page devices.
if "$NDK_BIN/llvm-readelf" -lW "$SO" | awk '$1 == "LOAD" && $NF != "0x4000" { bad = 1 } END { exit bad }'; then
    echo "== $LIB: LOAD segments 16 KB aligned"
else
    echo "build-apk.sh: warning: $LIB has LOAD segments not aligned to 16 KB (max-page-size flag missing?)" >&2
fi

echo "== package"
rm -rf "$STAGE" "$UNSIGNED" "$ALIGNED" "$APK" "$APK.idsig"
mkdir -p "$STAGE/lib/arm64-v8a"
JAVA_OUT="$BUILD/$NAME-java"
rm -rf "$JAVA_OUT"

# The packing the legacy app shipped with: major*10000 + minor*100 + patch, and a pre-release of x.y.0 takes the
# code just below it, so every release installs over the one before.
version_code() {
    echo "$1" | awk -F- '{
        n = split($1, part, ".")
        code = part[1] * 10000 + part[2] * 100 + part[3]
        if (part[2] >= 100 || part[3] >= 99) { print "minor must stay below 100 and patch below 99" > "/dev/stderr"; exit 1 }
        if (NF > 1) {
            if (part[3] != 0 || code == 0) { print "only a .0 release can have pre-releases" > "/dev/stderr"; exit 1 }
            code -= 1
        }
        print code
    }'
}

# A nightly's date and its run that day (1.2.0-nightly.20261206.2 is 202612062), so each installs over the last.
nightly_code() {
    echo "$1" | sed -n 's/^.*-nightly\.\([0-9]\{8\}\)\(\.\([1-9]\)\)\{0,1\}$/\1 \3/p' |
        awk 'NF { print $1 * 10 + ($2 == "" ? 0 : $2) }'
}

MANIFEST="$ANDROID_DIR/AndroidManifest.xml"
if [ "$app" = kopuz ]; then
    # Kopuz has one version, kopuz's own.
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$KOPUZ_DIR/Cargo.toml" | head -n 1)
    [ -n "$version" ] || { echo "build-apk.sh: no version in $KOPUZ_DIR/Cargo.toml" >&2; exit 1; }
    case $version in
        *-nightly.*)
            code=$(nightly_code "$version")
            [ -n "$code" ] || { echo "build-apk.sh: $version has no android versionCode" >&2; exit 1; }
            # Kopuz Nightly installs beside Kopuz, as on the desktop, so it never replaces a release install.
            MANIFEST="$BUILD/$NAME-AndroidManifest.xml"
            sed -e 's/package="moe\.kopuz\.kopuz"/package="moe.kopuz.kopuz.nightly"/' \
                -e 's/android:label="Kopuz"/android:label="Kopuz Nightly"/' \
                "$ANDROID_DIR/AndroidManifest.xml" >"$MANIFEST"
            grep -q 'package="moe.kopuz.kopuz.nightly"' "$MANIFEST" && grep -q 'android:label="Kopuz Nightly"' "$MANIFEST" ||
                { echo "build-apk.sh: could not rename the manifest for Kopuz Nightly" >&2; exit 1; }
            ;;
        *)
            code=$(version_code "$version") || { echo "build-apk.sh: $version has no android versionCode" >&2; exit 1; }
            ;;
    esac
    printf 'versionName=%s\nversionCode=%s\n' "$version" "$code" >"$BUILD/android-version.txt"
    echo "== version $version ($code)"
fi

set -- link -o "$UNSIGNED" -I "$PLATFORM_JAR" \
    --manifest "$MANIFEST" \
    --min-sdk-version "$ANDROID_API" --target-sdk-version "${PLATFORM#android-}"
[ "$profile" = debug ] && set -- "$@" --debug-mode
RES_DIR="$ANDROID_DIR/res"
if [ "$app" = kopuz ]; then
    set -- "$@" --version-name "$version" --version-code "$code"
    # The launcher icon is the legacy app's logo; the launcher scales it to each density.
    RES_DIR="$BUILD/$NAME-res"
    rm -rf "$RES_DIR"
    cp -R "$ANDROID_DIR/res" "$RES_DIR"
    mkdir -p "$RES_DIR/mipmap-xxxhdpi"
    cp "$GPUI_DIR/assets/logo.png" "$RES_DIR/mipmap-xxxhdpi/ic_launcher.png"
fi
if [ -d "$RES_DIR" ]; then
    "$AAPT2" compile --dir "$RES_DIR" -o "$BUILD/$NAME-res.zip"
    set -- "$@" "$BUILD/$NAME-res.zip"
fi
# The shared Kotlin from daemon/player reads its resources as moe.kopuz.kopuz.R.
[ -d "$ANDROID_DIR/java" ] && set -- "$@" --java "$JAVA_OUT/gen" --custom-package moe.kopuz.kopuz
"$AAPT2" "$@"

if [ -d "$ANDROID_DIR/java" ]; then
    echo "== classes.dex"
    mkdir -p "$JAVA_OUT/classes"
    stdlib=${KOTLIN_STDLIB:-$BUILD/kotlin-stdlib-2.0.21.jar}
    if [ ! -f "$stdlib" ] && ! curl -fsSL -o "$stdlib" \
        https://repo1.maven.org/maven2/org/jetbrains/kotlin/kotlin-stdlib/2.0.21/kotlin-stdlib-2.0.21.jar; then
        rm -f "$stdlib"
        stdlib=$(ls "$HOME"/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-stdlib/*/*/kotlin-stdlib-[0-9]*.jar 2>/dev/null \
            | grep -v -e sources -e javadoc | sort -V | head -n 1)
        [ -n "$stdlib" ] || { echo "build-apk.sh: no kotlin-stdlib (set KOTLIN_STDLIB)" >&2; exit 1; }
    fi
    find "$ANDROID_DIR/java" "$JAVA_OUT/gen" -name '*.java' | LC_ALL=C sort >"$JAVA_OUT/sources.txt"
    # Kotlin first, reading the Java sources: each side calls into the other.
    if [ -f "$ANDROID_DIR/kotlin-sources.txt" ]; then
        # Each listed file is this repo's, or else kopuz's (the daemon's half of the media session).
        while IFS= read -r source; do
            if [ -f "$GPUI_DIR/$source" ]; then echo "$GPUI_DIR/$source"; else echo "$KOPUZ_DIR/$source"; fi
        done <"$ANDROID_DIR/kotlin-sources.txt" >"$JAVA_OUT/kotlin-sources.txt"
        cat "$JAVA_OUT/sources.txt" >>"$JAVA_OUT/kotlin-sources.txt"
        if command -v kotlinc >/dev/null 2>&1; then
            set -- kotlinc
        else
            set -- nix shell nixpkgs#kotlin --command kotlinc
        fi
        "$@" -nowarn -no-stdlib -no-reflect -jvm-target 11 -language-version 2.0 -api-version 2.0 -cp "$PLATFORM_JAR:$stdlib" \
            -d "$JAVA_OUT/classes" @"$JAVA_OUT/kotlin-sources.txt"
    fi
    javac --release 11 -nowarn -cp "$PLATFORM_JAR:$JAVA_OUT/classes:$stdlib" -d "$JAVA_OUT/classes" @"$JAVA_OUT/sources.txt"
    find "$JAVA_OUT/classes" -name '*.class' | LC_ALL=C sort >"$JAVA_OUT/classes.txt"
    "$BUILD_TOOLS/d8" --release --min-api "$ANDROID_API" --lib "$PLATFORM_JAR" --output "$STAGE" \
        @"$JAVA_OUT/classes.txt" "$stdlib"
fi
cp "$SO" "$STAGE/lib/arm64-v8a/$LIB"
# The whole app's line tables make a ~700 MB library; the symbol table stays for backtraces.
if [ "$app" = kopuz ]; then
    "$NDK_BIN/llvm-strip" --strip-debug "$STAGE/lib/arm64-v8a/$LIB"
fi

# Stored (-0), so zipalign can page-align the .so and the loader can map it from the APK.
if [ "$fdroid" = 1 ]; then
    export TZ=UTC
    touch -t 198001010000 "$STAGE/lib" "$STAGE/lib/arm64-v8a" "$STAGE/lib/arm64-v8a/$LIB" "$STAGE"/classes*.dex
fi
(cd "$STAGE" && zip -q -0 -X -r "$UNSIGNED" lib $(ls classes*.dex 2>/dev/null))
"$ZIPALIGN" -f -P 16 4 "$UNSIGNED" "$ALIGNED"
"$ZIPALIGN" -c -P 16 4 "$ALIGNED"

if [ "$fdroid" = 1 ]; then
    mv "$ALIGNED" "$APK"
    rm -rf "$STAGE" "$UNSIGNED"
    "$AAPT2" dump badging "$APK"
    exit 0
fi

if [ "$app" = kopuz ] && [ -n "${KOPUZ_ANDROID_KEYSTORE:-}" ]; then
    echo "== release key $KOPUZ_ANDROID_KEYSTORE"
    : "${KOPUZ_ANDROID_KEYSTORE_PASSWORD:?set with KOPUZ_ANDROID_KEYSTORE}"
    : "${KOPUZ_ANDROID_KEY_ALIAS:?set with KOPUZ_ANDROID_KEYSTORE}"
    # Through the environment, so the passwords never show up in a process list.
    KOPUZ_ANDROID_KEY_PASSWORD=${KOPUZ_ANDROID_KEY_PASSWORD:-$KOPUZ_ANDROID_KEYSTORE_PASSWORD}
    export KOPUZ_ANDROID_KEYSTORE_PASSWORD KOPUZ_ANDROID_KEY_PASSWORD
    "$APKSIGNER" sign --ks "$KOPUZ_ANDROID_KEYSTORE" \
        --ks-pass env:KOPUZ_ANDROID_KEYSTORE_PASSWORD --key-pass env:KOPUZ_ANDROID_KEY_PASSWORD \
        --ks-key-alias "$KOPUZ_ANDROID_KEY_ALIAS" --out "$APK" "$ALIGNED"
else
    if [ ! -f "$KEYSTORE" ]; then
        echo "== new debug keystore $KEYSTORE"
        keytool -genkeypair -noprompt -keystore "$KEYSTORE" -storetype PKCS12 \
            -storepass android -keypass android -alias androiddebugkey \
            -keyalg RSA -keysize 2048 -validity 10000 \
            -dname "CN=Android Debug,O=Android,C=US"
    fi
    "$APKSIGNER" sign --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android \
        --ks-key-alias androiddebugkey --out "$APK" "$ALIGNED"
fi
"$APKSIGNER" verify --min-sdk-version "$ANDROID_API" "$APK"
rm -rf "$STAGE" "$UNSIGNED" "$ALIGNED"

echo "== $APK ($(wc -c <"$APK" | tr -d ' ') bytes)"
unzip -v "$APK" | grep -E "lib/|Method" || true
"$AAPT2" dump badging "$APK"
