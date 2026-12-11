package org.listentomenow.listen_to_me_now

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.os.Build
import android.util.Log

/**
 * Hands the application context and the mixer rate to the Rust engine
 * when the process starts (docs/adr/0001, D9). cpal's AAudio backend needs
 * the context, and the engine opens every stream at the mixer rate so
 * Android never resamples (D4, MixerRate). Also pauses playback when audio
 * is about to move to the loudspeaker.
 */
object AudioBootstrap {
    private const val TAG = "AudioBootstrap"

    fun init(context: Context) {
        val app = context.applicationContext
        try {
            System.loadLibrary("rust_lib_listen_to_me_now")
            nativeInit(app, mixerRate(app))
        } catch (error: UnsatisfiedLinkError) {
            // The engine then reports its output as unavailable.
            Log.e(TAG, "audio engine library not loaded", error)
            return
        }
        listenForNoisy(app)
    }

    /** The system mixer rate, or 0 when Android does not say. */
    private fun mixerRate(context: Context): Int {
        val audio = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        return audio?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)?.toIntOrNull() ?: 0
    }

    /** Headphones unplugged or Bluetooth lost: pause instead of playing out loud. */
    private fun listenForNoisy(context: Context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                    nativeBecomingNoisy()
                }
            }
        }
        val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(receiver, filter)
        }
    }

    @JvmStatic
    private external fun nativeInit(context: Context, mixerRate: Int)

    @JvmStatic
    private external fun nativeBecomingNoisy()
}
