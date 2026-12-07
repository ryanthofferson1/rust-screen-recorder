//! Screen-recorder core, driven over JNI.
//!
//! Flow:
//!   Kotlin gets user consent -> obtains a `MediaProjection` -> calls `nativeStart`.
//!   Rust builds a `MediaRecorder` (H.264 / MP4, surface input), creates a
//!   `VirtualDisplay` that mirrors the screen into the recorder's surface, and starts it.
//!   `nativeStop` tears everything down and finalises the MP4.

use std::sync::Mutex;

use jni::errors::Result as JniResult;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use log::{error, info, LevelFilter};

// Android constants (values from the platform SDK).
const VIDEO_SOURCE_SURFACE: jint = 2; // MediaRecorder.VideoSource.SURFACE
const OUTPUT_FORMAT_MPEG_4: jint = 2; // MediaRecorder.OutputFormat.MPEG_4
const VIDEO_ENCODER_H264: jint = 2; // MediaRecorder.VideoEncoder.H264
const VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR: jint = 16; // DisplayManager flag

struct Session {
    recorder: GlobalRef,
    display: GlobalRef,
    projection: GlobalRef,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn lock_session() -> std::sync::MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Swallow any pending Java exception so later JNI calls stay legal.
fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

fn configure_and_start(
    env: &mut JNIEnv,
    recorder: &JObject,
    projection: &JObject,
    path: &JString,
    width: jint,
    height: jint,
    dpi: jint,
    fps: jint,
    bitrate: jint,
) -> JniResult<GlobalRef> {
    // Order matters: source -> format -> output -> size/encoder -> prepare.
    env.call_method(recorder, "setVideoSource", "(I)V", &[JValue::Int(VIDEO_SOURCE_SURFACE)])?;
    env.call_method(recorder, "setOutputFormat", "(I)V", &[JValue::Int(OUTPUT_FORMAT_MPEG_4)])?;
    env.call_method(
        recorder,
        "setOutputFile",
        "(Ljava/lang/String;)V",
        &[JValue::Object(path)],
    )?;
    env.call_method(recorder, "setVideoSize", "(II)V", &[JValue::Int(width), JValue::Int(height)])?;
    env.call_method(recorder, "setVideoEncoder", "(I)V", &[JValue::Int(VIDEO_ENCODER_H264)])?;
    env.call_method(recorder, "setVideoEncodingBitRate", "(I)V", &[JValue::Int(bitrate)])?;
    env.call_method(recorder, "setVideoFrameRate", "(I)V", &[JValue::Int(fps)])?;
    env.call_method(recorder, "prepare", "()V", &[])?;

    let surface = env
        .call_method(recorder, "getSurface", "()Landroid/view/Surface;", &[])?
        .l()?;

    let name = env.new_string("RustScreenRecorder")?;
    let null = JObject::null();
    let display = env
        .call_method(
            projection,
            "createVirtualDisplay",
            "(Ljava/lang/String;IIIILandroid/view/Surface;\
             Landroid/hardware/display/VirtualDisplay$Callback;Landroid/os/Handler;)\
             Landroid/hardware/display/VirtualDisplay;",
            &[
                JValue::Object(&name),
                JValue::Int(width),
                JValue::Int(height),
                JValue::Int(dpi),
                JValue::Int(VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR),
                JValue::Object(&surface),
                JValue::Object(&null),
                JValue::Object(&null),
            ],
        )?
        .l()?;

    env.call_method(recorder, "start", "()V", &[])?;
    env.new_global_ref(&display)
}

fn start_recording(
    env: &mut JNIEnv,
    context: &JObject,
    projection: &JObject,
    path: &JString,
    width: jint,
    height: jint,
    dpi: jint,
    fps: jint,
    bitrate: jint,
) -> JniResult<Session> {
    // MediaRecorder(Context) exists on API 31+; older releases only have the no-arg ctor.
    let recorder = match env.new_object(
        "android/media/MediaRecorder",
        "(Landroid/content/Context;)V",
        &[JValue::Object(context)],
    ) {
        Ok(r) => r,
        Err(_) => {
            clear_exception(env);
            env.new_object("android/media/MediaRecorder", "()V", &[])?
        }
    };

    match configure_and_start(env, &recorder, projection, path, width, height, dpi, fps, bitrate) {
        Ok(display) => Ok(Session {
            recorder: env.new_global_ref(&recorder)?,
            display,
            projection: env.new_global_ref(projection)?,
        }),
        Err(e) => {
            // Don't leak a half-configured recorder.
            clear_exception(env);
            let _ = env.call_method(&recorder, "release", "()V", &[]);
            clear_exception(env);
            Err(e)
        }
    }
}

fn stop_recording(env: &mut JNIEnv, session: Session) {
    // stop() throws RuntimeException if no frames were recorded; that's non-fatal.
    if env.call_method(&session.recorder, "stop", "()V", &[]).is_err() {
        clear_exception(env);
    }
    let _ = env.call_method(&session.recorder, "reset", "()V", &[]);
    clear_exception(env);
    let _ = env.call_method(&session.recorder, "release", "()V", &[]);
    clear_exception(env);
    let _ = env.call_method(&session.display, "release", "()V", &[]);
    clear_exception(env);
    let _ = env.call_method(&session.projection, "stop", "()V", &[]);
    clear_exception(env);
}

#[no_mangle]
pub extern "system" fn Java_com_example_rustrecorder_NativeRecorder_nativeStart<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    context: JObject<'l>,
    projection: JObject<'l>,
    path: JString<'l>,
    width: jint,
    height: jint,
    dpi: jint,
    fps: jint,
    bitrate: jint,
) -> jboolean {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(LevelFilter::Info)
            .with_tag("RustRecorder"),
    );

    let mut guard = lock_session();
    if guard.is_some() {
        error!("nativeStart called while already recording");
        return JNI_FALSE;
    }

    match start_recording(&mut env, &context, &projection, &path, width, height, dpi, fps, bitrate) {
        Ok(session) => {
            info!("recording started ({width}x{height} @ {fps}fps, {bitrate} bps)");
            *guard = Some(session);
            JNI_TRUE
        }
        Err(e) => {
            error!("failed to start recording: {e}");
            JNI_FALSE
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_rustrecorder_NativeRecorder_nativeStop<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
) {
    let session = lock_session().take();
    if let Some(session) = session {
        stop_recording(&mut env, session);
        info!("recording stopped");
    }
}

#[no_mangle]
pub extern "system" fn Java_com_example_rustrecorder_NativeRecorder_nativeIsRecording<'l>(
    _env: JNIEnv<'l>,
    _class: JClass<'l>,
) -> jboolean {
    if lock_session().is_some() { JNI_TRUE } else { JNI_FALSE }
}
