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
import uniffi.keycove_mobile.findLoginsOn
import uniffi.keycove_mobile.findOneTimeCodesOn
import uniffi.keycove_mobile.isUnlocked

/**
 * Keycove in the autofill framework: suggestions under sign-in fields and in the keyboard, in
 * apps and in browsers that support autofill services. Locked, it offers "Unlock Keycove",
 * which unlocks and fills in one go.
 */
class KeycoveAutofillService : AutofillService() {
    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        // A login picked from the last response for an app is linked to it (before this request
        // replaces that response's history).
        linkPicked()
        try {
            val form = Form.parse(request.fillContexts.map { it.structure })
            if (form.isEmpty || skipped(form.packageName)) {
                callback.onSuccess(null)
                return
            }
            // An app the person excluded (Settings › Autofill › Excluded apps), by the hints kept
            // for while locked: no suggestions there, no offer to save, or neither.
            val noFill = ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Fill)
            if (noFill && ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)) {
                callback.onSuccess(null)
                return
            }
            val inlineRequest = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) request.inlineSuggestionsRequest else null
            if (!isUnlocked()) {
                // Nothing saved here (by the hints kept while locked): no "Unlock Keycove" on every
                // form of the web, only the offer to save, as unlocked. No hints yet: as before.
                // Suggestions off for the app: only the offer to save too.
                if (noFill || LoginHints.hinted(form.pages, form.packageName) == false) {
                    callback.onSuccess(saveOnly(form, Datasets.neverAsk(form)))
                    return
                }
                val inline = Datasets.Inline(inlineRequest)
                val response = FillResponse.Builder()
                    .addDataset(
                        Datasets.opener(
                            this, form, getString(R.string.autofill_unlock), form.webDomain ?: appLabel(form.packageName),
                            Datasets.sender(this, form, autoFill = true), inline,
                        ),
                    )
                Datasets.setSave(response, form, neverAsk = Datasets.neverAsk(form))
                callback.onSuccess(response.build())
                return
            }
            Session.touch()
            if (noFill) {
                // Suggestions off for the app: only the offer to save, which a saved login's
                // update still gets where new logins aren't offered.
                val neverAsk = Datasets.neverAsk(form) && (form.isCodeOnly || findLoginsOn(form.pages, form.packageName).isEmpty())
                callback.onSuccess(saveOnly(form, neverAsk))
                return
            }
            val matches = if (form.isCodeOnly) {
                findOneTimeCodesOn(form.pages, form.packageName)
            } else {
                findLoginsOn(form.pages, form.packageName)
            }
            callback.onSuccess(Datasets.response(this, form, matches, inlineRequest))
        } catch (failed: Exception) {
            Log.w("Keycove", "fill request failed", failed)
            callback.onSuccess(null)
        }
    }

    override fun onSaveRequest(request: SaveRequest, callback: SaveCallback) {
        linkPicked()
        val form = savedForm(request.fillContexts.map { it.structure })
        if (form.password.isNullOrEmpty() || skipped(form.packageName)) {
            callback.onSuccess()
            return
        }
        if (isUnlocked()) {
            // The library decides; nothing to ask (same password, a new login on a never-save
            // site) skips the screen. The top page and the frame, as filling ranks them.
            val offer = runCatching {
                Capture(form.pages, form.packageName, appLabel(form.packageName)).offer(form.username.orEmpty(), form.password.orEmpty())
            }.getOrNull()
            if (offer != null && offer.action in Capture.NOTHING_TO_ASK) {
                callback.onSuccess()
                return
            }
            // A new login in a browser excluded from saving (an app's own is the library's call).
            if (offer?.action == "add" && ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)) {
                callback.onSuccess()
                return
            }
        } else if (Datasets.neverAsk(form)) {
            // Locked, an update can't be told from a new login; a never-save site (or an app
            // excluded from saving) doesn't ask to unlock for it.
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

    /**
     * The system lets go of the service a little after a form is done: a dataset picked there
     * (filled without Keycove running) is linked now rather than at the next form.
     */
    override fun onDisconnected() {
        linkPicked()
        super.onDisconnected()
    }

    /** Links the logins picked from the last response to their apps ([AppLinking.fromHistory]). */
    private fun linkPicked() {
        try {
            AppLinking.fromHistory(this, fillEventHistory)
        } catch (failed: Exception) {
            Log.w("Keycove", "fill history failed", failed)
        }
    }

    /** Only the offer to save what gets typed (none with [neverAsk], or nothing to save): no suggestions. */
    private fun saveOnly(form: Form, neverAsk: Boolean): FillResponse? {
        if (Datasets.saveInfo(form, neverAsk) == null) return null
        val response = FillResponse.Builder()
        Datasets.setSave(response, form, neverAsk)
        return response.build()
    }

    /**
     * What was sent: the screen now (else every context as one, as before contexts were told
     * apart). With no username typed there, the one typed on an earlier screen of the same site
     * or app: a two-step sign-in whose username screen was held ([Datasets.HELD_USERNAME]).
     */
    private fun savedForm(structures: List<android.app.assist.AssistStructure>): Form {
        val current = Form.parse(structures).takeUnless { it.password.isNullOrEmpty() } ?: Form.merged(structures)
        if (!current.username.isNullOrBlank()) return current
        return Form.earlierUsername(structures, current)?.let(current::withUsername) ?: current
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
