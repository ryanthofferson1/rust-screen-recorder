# Rust Screen Recorder (Android)

Screen recording where the recording pipeline lives in Rust (`src/lib.rs`):
it builds a `MediaRecorder` (H.264/MP4), creates a `VirtualDisplay` from the
`MediaProjection`, and manages start/stop, all through JNI.

A small Kotlin shell (~150 lines) exists only because Android mandates it:
the consent dialog (`createScreenCaptureIntent`) needs an Activity result, and
Android 10+ requires a foreground service of type `mediaProjection`.

## Build

1. Install: Android Studio (SDK + NDK), Rust, then
   `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`
   and `cargo install cargo-ndk`. Set `ANDROID_NDK_HOME`.
2. `./build_rust.sh`  -> drops `librust_recorder.so` into `android/app/src/main/jniLibs/`
3. Open `android/` in Android Studio (it generates the Gradle wrapper), plug in a phone, Run.
   Re-run step 2 whenever you change the Rust code.

## Use

Tap **Start recording** -> accept the system prompt -> use your phone ->
tap **Stop** (in the app or the notification). Videos land in `Movies/RustRecorder`.

## Defaults (edit in `RecorderService.kt`)

30 fps, 8 Mbps, long side capped at 1920px, no audio, minSdk 29.

## Known limits

- Recording size is fixed at start; rotating the phone mid-recording is not handled.
- Audio: add `RECORD_AUDIO`, then call `setAudioSource(MIC=1)`, `setAudioEncoder(AAC=3)` in
  `configure_and_start` (audio source must be set before `setOutputFormat`).
- Apps that set `FLAG_SECURE` (banking, DRM video) record as black. That's an OS rule.

## Getting an APK

**Option A: GitHub Actions (nothing to install)**
1. Push this folder to a new GitHub repo (as the repo root).
2. Open the repo's **Actions** tab -> **Build APK** -> wait for it to finish.
3. Download the `rust-screen-recorder-apk` artifact, unzip, and install `app-debug.apk` on your phone
   (enable "Install unknown apps" when prompted).

**Option B: locally**
1. `./build_rust.sh`
2. `cd android && gradle assembleDebug` (or Build > Build APK(s) in Android Studio)
3. The APK is at `android/app/build/outputs/apk/debug/app-debug.apk`.
   Install with `adb install -r app-debug.apk`.

The debug APK is signed with Android's debug key, which is fine for personal use.
