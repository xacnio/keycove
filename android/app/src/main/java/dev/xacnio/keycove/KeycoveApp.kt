package dev.xacnio.keycove

import android.app.Application
import java.util.Locale

class KeycoveApp : Application() {
    override fun onCreate() {
        super.onCreate()
        // The active profile's folder (the data folder itself for the first one).
        uniffi.keycove_mobile.start(Profiles.init(this), Locale.getDefault().language)
        Session.init(this)
        Renewals.init(this)
        Shortcuts.publish(this)
    }
}
