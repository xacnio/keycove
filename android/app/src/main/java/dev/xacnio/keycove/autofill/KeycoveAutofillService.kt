package dev.xacnio.keycove.autofill

import android.content.Intent
import android.os.Build
import android.os.CancellationSignal
import android.service.autofill.AutofillService
import android.service.autofill.FillCallback
import android.service.autofill.FillRequest
import android.service.autofill.FillResponse
import android.service.autofill.SaveCallback
import android.service.autofill.SaveRequest
import android.util.Log
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.findLogins
import uniffi.keycove_mobile.findOneTimeCodes
import uniffi.keycove_mobile.isUnlocked

/**
 * Keycove in the autofill framework: suggestions under sign-in fields and in the keyboard, in
 * apps and in browsers that support autofill services. Locked, it offers "Unlock Keycove",
 * which unlocks and fills in one go.
 */
class KeycoveAutofillService : AutofillService() {
    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        try {
            val form = Form.parse(request.fillContexts.map { it.structure })
            if (form.isEmpty || skipped(form.packageName)) {
                callback.onSuccess(null)
                return
            }
            val inlineRequest = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) request.inlineSuggestionsRequest else null
            if (!isUnlocked()) {
                val inline = Datasets.Inline(inlineRequest)
                val response = FillResponse.Builder()
                    .addDataset(
                        Datasets.opener(
                            this, form, getString(R.string.autofill_unlock), form.webDomain ?: appLabel(form.packageName),
                            Datasets.sender(this, form, autoFill = true), inline,
                        ),
                    )
                Datasets.saveInfo(form)?.let(response::setSaveInfo)
                callback.onSuccess(response.build())
                return
            }
            Session.touch()
            val matches = if (form.isCodeOnly) {
                findOneTimeCodes(form.webDomain, form.packageName.takeIf { form.webDomain == null })
            } else {
                findLogins(form.webDomain, form.packageName.takeIf { form.webDomain == null })
            }
            callback.onSuccess(Datasets.response(this, form, matches, inlineRequest))
        } catch (failed: Exception) {
            Log.w("Keycove", "fill request failed", failed)
            callback.onSuccess(null)
        }
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) {
        val form = Form.parse(request.fillContexts.map { it.structure })
        if (form.password.isNullOrEmpty() || skipped(form.packageName)) {
            callback.onSuccess()
            return
        }
        val intent = SaveActivity.intent(this, form)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            callback.onSuccess(activitySender(this, 0, intent, android.app.PendingIntent.FLAG_IMMUTABLE))
        } else {
            startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            callback.onSuccess()
        }
    }

    private fun appLabel(packageName: String): String = appLabel(this, packageName)

    /** Keycove itself, and the phone's own screens: a screen lock PIN is not a login. */
    private fun skipped(app: String) = app == packageName || app in SYSTEM_APPS

    private companion object {
        val SYSTEM_APPS = setOf(
            "android", "com.android.settings", "com.android.systemui", "com.android.permissioncontroller",
            "com.google.android.permissioncontroller", "com.samsung.android.biometrics.app.setting",
            "com.android.keyguard", "com.samsung.android.app.settings",
        )
    }
}

fun appLabel(context: android.content.Context, packageName: String): String = try {
    val info = context.packageManager.getApplicationInfo(packageName, 0)
    context.packageManager.getApplicationLabel(info).toString()
} catch (_: Exception) {
    packageName
}
