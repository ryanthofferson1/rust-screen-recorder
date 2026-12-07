package com.example.rustrecorder

import android.content.Context
import android.media.projection.MediaProjection

/** Bindings to the Rust library (librust_recorder.so). */
object NativeRecorder {
    init { System.loadLibrary("rust_recorder") }

    @JvmStatic external fun nativeStart(
        context: Context, projection: MediaProjection, path: String,
        width: Int, height: Int, dpi: Int, fps: Int, bitrate: Int
    ): Boolean

    @JvmStatic external fun nativeStop()
    @JvmStatic external fun nativeIsRecording(): Boolean
}
