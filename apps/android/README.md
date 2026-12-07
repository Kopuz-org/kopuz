# Kopuz for Android (Jetpack Compose)

The native Android frontend: a Jetpack Compose UI on Material 3 Expressive over the Kopuz daemon core.

- `core/` is a Rust `cdylib`. `KopuzCore.start` boots the daemon core inside the app's process and
  serves it with `kopuzd` on a Unix socket in the app's private files directory.
- `app/` is the Compose app. It talks to that socket over gRPC with a client generated from
  `shared/proto/proto/kopuz.proto` (linked into `app/src/main/proto`), the same contract every
  frontend speaks, and compiles the player's shared Kotlin from `daemon/player/android-src`.

## Build

Needs the Android SDK (platform 37.1), NDK 26.3.11579264, JDK 17+ and rustup with the
`aarch64-linux-android` target. Gradle cross-compiles the core through `scripts/build-core.sh`.

```sh
cd apps/android
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

The debug build installs as `moe.kopuz.kopuz.compose`, beside the GPUI app.
