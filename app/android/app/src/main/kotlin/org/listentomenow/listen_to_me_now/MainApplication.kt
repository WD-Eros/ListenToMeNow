package org.listentomenow.listen_to_me_now

import android.app.Application

/**
 * Starts the audio bootstrap for every entry point of the process (the
 * activity today, a background playback service later), before any
 * Flutter engine runs.
 */
class MainApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        AudioBootstrap.init(this)
    }
}
