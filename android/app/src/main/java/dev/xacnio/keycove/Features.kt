package dev.xacnio.keycove

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.view.autofill.AutofillManager
import dev.xacnio.keycove.accessibility.KeycoveAccessibilityService

/** Whether the system parts of Keycove are switched on, and where to switch them. */
object Features {
    fun autofillOn(context: Context): Boolean =
        context.getSystemService(AutofillManager::class.java)?.hasEnabledAutofillServices() == true

    fun openAutofillSettings(context: Context) {
        val intent = Intent(Settings.ACTION_REQUEST_SET_AUTOFILL_SERVICE, Uri.parse("package:${context.packageName}"))
        runCatching { context.startActivity(intent) }.onFailure {
            context.startActivity(Intent(Settings.ACTION_SETTINGS))
        }
    }

    fun accessibilityOn(context: Context): Boolean {
        val enabled = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: return false
        val me = ComponentName(context, KeycoveAccessibilityService::class.java)
        return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
    }

    fun openAccessibilitySettings(context: Context) {
        context.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** The floating button may be hidden while the accessibility service stays on. */
    var bubble: Boolean
        get() = Session.prefs().getBoolean("bubble", true)
        set(value) = Session.prefs().edit().putBoolean("bubble", value).apply()

    /** Show the button only for sign-in forms (password on screen), not every text field. */
    var bubbleOnlyLogins: Boolean
        get() = Session.prefs().getBoolean("bubble_only_logins", true)
        set(value) = Session.prefs().edit().putBoolean("bubble_only_logins", value).apply()
}
