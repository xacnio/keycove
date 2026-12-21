// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

    /** Only via [dev.xacnio.keycove.ui.rememberAccessibilitySetup], which shows Play's disclosure. */
    fun openAccessibilitySettings(context: Context) {
        context.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** Bump when the a11y_disclosure_* text changes so it is asked again. */
    const val A11Y_DISCLOSURE_VERSION = 1
    private const val A11Y_DISCLOSURE_KEY = "accessibility_disclosure_accepted"

    var accessibilityDisclosureAccepted: Boolean
        get() = Session.prefs().getInt(A11Y_DISCLOSURE_KEY, 0) >= A11Y_DISCLOSURE_VERSION
        set(value) = Session.prefs().edit().apply {
            if (value) putInt(A11Y_DISCLOSURE_KEY, A11Y_DISCLOSURE_VERSION) else remove(A11Y_DISCLOSURE_KEY)
        }.apply()

    val passkeysSupported: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE

    /** False before Android 14 or when the system can't tell. */
    fun passkeysOn(context: Context): Boolean =
        passkeysSupported && runCatching { credentialProviderOn(context) }.getOrDefault(false)

    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    private fun credentialProviderOn(context: Context): Boolean =
        context.getSystemService(android.credentials.CredentialManager::class.java)
            ?.isEnabledCredentialProviderService(ComponentName(context, KeycoveCredentialService::class.java)) == true

    /** Falls back to the autofill choice where the credential provider settings are missing. */
    fun openPasskeySettings(context: Context) {
        if (!passkeysSupported) return openAutofillSettings(context)
        val intent = Intent(Settings.ACTION_CREDENTIAL_PROVIDER, Uri.parse("package:${context.packageName}"))
        runCatching { context.startActivity(intent) }.onFailure { openAutofillSettings(context) }
    }

    var bubble: Boolean
        get() = Session.prefs().getBoolean("bubble", true)
        set(value) = Session.prefs().edit().putBoolean("bubble", value).apply()

    var bubbleOnlyLogins: Boolean
        get() = Session.prefs().getBoolean("bubble_only_logins", true)
        set(value) = Session.prefs().edit().putBoolean("bubble_only_logins", value).apply()
}
