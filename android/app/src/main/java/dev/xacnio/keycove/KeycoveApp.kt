package dev.xacnio.keycove

import android.app.Application
import java.io.File
import java.util.Locale

class KeycoveApp : Application() {
    override fun onCreate() {
        super.onCreate()
        uniffi.keycove_mobile.start(File(filesDir, "vault").path, Locale.getDefault().language)
        Session.init(this)
    }
}
