# The NDK toolchain cargo needs to cross-compile the core for arm64 Android (POSIX sh, macOS or Linux).
#
#   . scripts/env.sh     # source it; status is 1 when the NDK is missing
#
# Overridable: ANDROID_HOME, ANDROID_NDK_VERSION, ANDROID_API. The compilers and archiver are exported
# under their per-target names (CC_aarch64_linux_android, ...), which the cc crate reads only for the
# Android target; a bare CC would also be used for host build scripts.

: "${ANDROID_HOME:=$HOME/Library/Android/sdk}"
: "${ANDROID_NDK_VERSION:=26.3.11579264}"
: "${ANDROID_API:=31}"

ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$ANDROID_NDK_VERSION"
ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
# The NDK ships one prebuilt toolchain per host; macOS keeps the x86_64 name on Apple silicon too.
case $(uname -s) in
    Linux) kopuz_env_host=linux-x86_64 ;;
    *) kopuz_env_host=darwin-x86_64 ;;
esac
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$kopuz_env_host/bin"

CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android$ANDROID_API-clang"
CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android$ANDROID_API-clang++"
AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
# 16 KB pages: Android 15+ devices and the ps16k system images need it; harmless on 4 KB.
CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

export ANDROID_HOME ANDROID_NDK_VERSION ANDROID_API ANDROID_NDK_HOME ANDROID_NDK_ROOT \
    CC_aarch64_linux_android CXX_aarch64_linux_android AR_aarch64_linux_android \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS
unset kopuz_env_host

if [ ! -x "$CC_aarch64_linux_android" ]; then
    echo "env.sh: no NDK compiler at $CC_aarch64_linux_android; install NDK $ANDROID_NDK_VERSION or set ANDROID_NDK_VERSION" >&2
    false
fi
