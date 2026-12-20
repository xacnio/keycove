package dev.xacnio.keycove

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.autofill.AutofillManager
import androidx.annotation.RequiresApi
import dev.xacnio.keycove.accessibility.KeycoveAccessibilityService
import dev.xacnio.keycove.passkey.KeycoveCredentialService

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

    /**
     * Android's accessibility settings. Only from [dev.xacnio.keycove.ui.rememberAccessibilitySetup], which
     * shows the disclosure Google Play asks for first.
     */
    fun openAccessibilitySettings(context: Context) {
        context.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** The accessibility disclosure's text (a11y_disclosure_*): raise it when that text changes, so it's asked again. */
    const val A11Y_DISCLOSURE_VERSION = 1
    private const val A11Y_DISCLOSURE_KEY = "accessibility_disclosure_accepted"

    /** Whether "Agree and continue" was chosen on the disclosure's current text (app-wide, not per profile). */
    var accessibilityDisclosureAccepted: Boolean
        get() = Session.prefs().getInt(A11Y_DISCLOSURE_KEY, 0) >= A11Y_DISCLOSURE_VERSION
        set(value) = Session.prefs().edit().apply {
            if (value) putInt(A11Y_DISCLOSURE_KEY, A11Y_DISCLOSURE_VERSION) else remove(A11Y_DISCLOSURE_KEY)
        }.apply()

    /** Passkeys through Android's Credential Manager: Android 14 and later. */
    val passkeysSupported: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE

    /** Whether Keycove is a turned-on passkey provider (false before Android 14, or when the system can't say). */
    fun passkeysOn(context: Context): Boolean =
        passkeysSupported && runCatching { credentialProviderOn(context) }.getOrDefault(false)

    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    private fun credentialProviderOn(context: Context): Boolean =
        context.getSystemService(android.credentials.CredentialManager::class.java)
            ?.isEnabledCredentialProviderService(ComponentName(context, KeycoveCredentialService::class.java)) == true

    /** Android's "Passwords, passkeys & accounts" (its credential providers); the autofill choice where it has none. */
    fun openPasskeySettings(context: Context) {
        if (!passkeysSupported) return openAutofillSettings(context)
        val intent = Intent(Settings.ACTION_CREDENTIAL_PROVIDER, Uri.parse("package:${context.packageName}"))
        runCatching { context.startActivity(intent) }.onFailure { openAutofillSettings(context) }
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
