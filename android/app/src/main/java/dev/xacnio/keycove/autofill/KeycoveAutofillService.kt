// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
import dev.xacnio.keycove.Problems
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.findLoginsOn
import uniffi.keycove_mobile.findOneTimeCodesOn
import uniffi.keycove_mobile.isUnlocked

/** Autofill service. While locked it offers "Unlock Keycove", which unlocks and fills in one go. */
class KeycoveAutofillService : AutofillService() {
    override fun onFillRequest(request: FillRequest, cancellationSignal: CancellationSignal, callback: FillCallback) {
        // Before this request replaces the last response's fill history.
        linkPicked()
        try {
            val form = Form.parse(request.fillContexts.map { it.structure })
            if (form.isEmpty || skipped(form.packageName)) {
                callback.onSuccess(null)
                return
            }
            // Excluded app, checked by hints so it works while locked.
            val noFill = ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Fill)
            if (noFill && ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)) {
                callback.onSuccess(null)
                return
            }
            val inlineRequest = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) request.inlineSuggestionsRequest else null
            // Any app can claim any site: what it gets back must not tell whether the vault knows the site.
            val claimed = form.site != null && !TrustedBrowsers.isTrusted(this, form.packageName)
            if (!Session.open()) {
                // Nothing hinted here: save offer only, no "Unlock Keycove" on every web form.
                if (noFill || (!claimed && LoginHints.hinted(form.pages, form.packageName) == false)) {
                    callback.onSuccess(saveOnly(form, Datasets.neverAsk(form)))
                    return
                }
                val inline = Datasets.Inline(inlineRequest)
                val response = FillResponse.Builder()
                    .addDataset(
                        Datasets.opener(
                            this, form, getString(R.string.autofill_unlock), placeName(this, form.packageName, form.webDomain),
                            Datasets.sender(this, form, autoFill = true), inline,
                        ),
                    )
                Datasets.setSave(response, form, neverAsk = Datasets.neverAsk(form))
                callback.onSuccess(response.build())
                return
            }
            Session.touch()
            if (noFill) {
                // An update of a saved login is still offered where new logins aren't.
                val neverAsk = Datasets.neverAsk(form) && (form.isCodeOnly || findLoginsOn(form.pages, form.packageName).isEmpty())
                callback.onSuccess(saveOnly(form, neverAsk))
                return
            }
            val matches = if (form.isCodeOnly) {
                findOneTimeCodesOn(form.pages, form.packageName)
            } else {
                findLoginsOn(form.pages, form.packageName)
            }
            callback.onSuccess(Datasets.response(this, form, matches, inlineRequest, claimed))
        } catch (failed: Exception) {
            Problems.note("autofill", "fill", failed)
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
        if (Session.open()) {
            // The library decides; nothing to ask (same password, never-save site) skips the screen.
            val offer = runCatching {
                Capture(form.pages, form.packageName, appLabel(form.packageName)).offer(form.username.orEmpty(), form.password.orEmpty())
            }.getOrNull()
            if (offer != null && offer.action in Capture.NOTHING_TO_ASK) {
                callback.onSuccess()
                return
            }
            // New login in an app excluded from saving.
            if (offer?.action == "add" && ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)) {
                callback.onSuccess()
                return
            }
        } else if (Datasets.neverAsk(form)) {
            // Locked, an update can't be told from a new login, so never-save pages don't ask to unlock.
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

    /** Links datasets picked from the last form now rather than at the next request. */
    override fun onDisconnected() {
        linkPicked()
        super.onDisconnected()
    }

    private fun linkPicked() {
        try {
            AppLinking.fromHistory(this, fillEventHistory)
        } catch (failed: Exception) {
            Problems.note("autofill", "history", failed)
        }
    }

    /** No suggestions; save offer only (none with [neverAsk]). */
    private fun saveOnly(form: Form, neverAsk: Boolean): FillResponse? {
        if (Datasets.saveInfo(form, neverAsk) == null) return null
        val response = FillResponse.Builder()
        Datasets.setSave(response, form, neverAsk)
        return response.build()
    }

    /** Without a username, takes one from a held username screen ([Datasets.HELD_USERNAME]). */
    private fun savedForm(structures: List<android.app.assist.AssistStructure>): Form {
        val current = Form.parse(structures).takeUnless { it.password.isNullOrEmpty() } ?: Form.merged(structures)
        if (!current.username.isNullOrBlank()) return current
        return Form.earlierUsername(structures, current)?.let(current::withUsername) ?: current
    }

    private fun appLabel(packageName: String): String = appLabel(this, packageName)

    /** A screen lock PIN is not a login. */
    private fun skipped(app: String) = app == packageName || app in SYSTEM_APPS

    private companion object {
        val SYSTEM_APPS = setOf(
            "android", "com.android.settings", "com.android.systemui", "com.android.permissioncontroller",
            "com.google.android.permissioncontroller", "com.samsung.android.biometrics.app.setting",
            "com.android.keyguard", "com.samsung.android.app.settings",
        )
    }
}

/** The site when a known browser shows it. Another app is named too: the site is only its word. */
fun placeName(context: android.content.Context, packageName: String, site: String?): String = when {
    site.isNullOrBlank() -> appLabel(context, packageName)
    TrustedBrowsers.isTrusted(context, packageName) -> site
    else -> "$site · ${appLabel(context, packageName)}"
}

fun appLabel(context: android.content.Context, packageName: String): String = try {
    val info = context.packageManager.getApplicationInfo(packageName, 0)
    context.packageManager.getApplicationLabel(info).toString()
} catch (_: Exception) {
    packageName
}
