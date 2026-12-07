package com.example.rustrecorder

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.MediaStore
import java.io.File
import kotlin.math.min

/**
 * Foreground service required by Android 10+ for screen capture.
 * Does only the Android-mandated plumbing; recording itself happens in Rust.
 */
class RecorderService : Service() {

    private var projection: MediaProjection? = null
    private var outputFile: File? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            finishRecording()
            return START_NOT_STICKY
        }
        if (NativeRecorder.nativeIsRecording()) return START_NOT_STICKY

        val resultCode = intent?.getIntExtra(EXTRA_RESULT_CODE, 0) ?: 0
        @Suppress("DEPRECATION")
        val data: Intent? = if (Build.VERSION.SDK_INT >= 33)
            intent?.getParcelableExtra(EXTRA_DATA, Intent::class.java)
        else intent?.getParcelableExtra(EXTRA_DATA)
        if (data == null) { stopSelf(); return START_NOT_STICKY }

        // Must be foreground BEFORE obtaining the MediaProjection (Android 14+).
        startForegroundCompat()

        val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        val proj = mpm.getMediaProjection(resultCode, data)
        // Android 14+ requires a callback to be registered before creating a VirtualDisplay.
        proj.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() { finishRecording() }
        }, Handler(Looper.getMainLooper()))
        projection = proj

        // Size: native resolution, capped at 1920 on the long side, rounded to even numbers.
        val m = resources.displayMetrics
        val scale = min(1f, 1920f / maxOf(m.widthPixels, m.heightPixels))
        val w = (m.widthPixels * scale).toInt() and 1.inv()
        val h = (m.heightPixels * scale).toInt() and 1.inv()

        val dir = getExternalFilesDir(Environment.DIRECTORY_MOVIES)!!.apply { mkdirs() }
        val file = File(dir, "rec_${System.currentTimeMillis()}.mp4")
        outputFile = file

        val ok = NativeRecorder.nativeStart(
            this, proj, file.absolutePath, w, h, m.densityDpi, 30, 8_000_000
        )
        if (!ok) finishRecording()
        return START_NOT_STICKY
    }

    private fun finishRecording() {
        if (NativeRecorder.nativeIsRecording()) NativeRecorder.nativeStop()
        projection = null
        outputFile?.let { exportToGallery(it) }
        outputFile = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Copy the finished MP4 into Movies/RustRecorder so it appears in the gallery. */
    private fun exportToGallery(src: File) {
        if (!src.exists() || src.length() == 0L) return
        val values = ContentValues().apply {
            put(MediaStore.Video.Media.DISPLAY_NAME, src.name)
            put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
            put(MediaStore.Video.Media.RELATIVE_PATH, "Movies/RustRecorder")
        }
        val uri = contentResolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values) ?: return
        contentResolver.openOutputStream(uri)?.use { out -> src.inputStream().use { it.copyTo(out) } }
        src.delete()
    }

    private fun startForegroundCompat() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, "Screen recording", NotificationManager.IMPORTANCE_LOW)
        )
        val stopIntent = PendingIntent.getService(
            this, 0, Intent(this, RecorderService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE
        )
        val notification = Notification.Builder(this, CHANNEL)
            .setContentTitle("Recording screen")
            .setSmallIcon(android.R.drawable.ic_media_play)
            .addAction(Notification.Action.Builder(null, "Stop", stopIntent).build())
            .setOngoing(true)
            .build()
        startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
    }

    override fun onDestroy() {
        if (NativeRecorder.nativeIsRecording()) NativeRecorder.nativeStop()
        super.onDestroy()
    }

    companion object {
        const val ACTION_STOP = "com.example.rustrecorder.STOP"
        const val EXTRA_RESULT_CODE = "result_code"
        const val EXTRA_DATA = "data"
        private const val CHANNEL = "recording"
    }
}
