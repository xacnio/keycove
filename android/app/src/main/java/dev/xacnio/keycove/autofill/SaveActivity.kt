// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.FormScreen
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.UnlockedOr
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.SaveOffer
import uniffi.keycove_mobile.SaveResult
import uniffi.keycove_mobile.saveCapturedOn
import uniffi.keycove_mobile.saveOfferOn

/** "Save this login?" after a form was sent. The library's `saveOfferOn` decides what to offer. */
class SaveActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        val pages = listOfNotNull(pageOf(intent.getStringExtra(EXTRA_SCHEME), domain))
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        val username = intent.getStringExtra(EXTRA_USERNAME).orEmpty()
        val password = intent.getStringExtra(EXTRA_PASSWORD).orEmpty()
        val appName = appLabel(this, packageName)
        val place = placeName(this, packageName, domain)
        setContent {
            KeycoveTheme {
                UnlockedOr(this, getString(R.string.unlock_to_save, place)) {
                    SaveForm(Capture(pages, packageName, appName), place, username, password)
                }
            }
        }
    }

    @Composable
    private fun SaveForm(capture: Capture, place: String, username: String, password: String) {
        val scope = rememberCoroutineScope()
        val first = remember { runCatching { capture.offer(username, password) }.getOrNull() }
        val excluded = remember { ExcludedApps.isExcluded(capture.packageName, ExcludedApps.Part.Save) }
        if (first == null || first.action in Capture.NOTHING_TO_ASK || (first.action == "add" && excluded)) {
            // Nothing new: same password, never-save site, or app excluded from saving.
            LaunchedEffect(Unit) { finish() }
            return
        }
        // Password-only screen: re-ask the library as the user types, since a username can flip add/update.
        val live = username.isBlank()
        var offer by remember { mutableStateOf(first) }
        // Lags behind while typing.
        var asked by remember { mutableStateOf(username to password) }
        val update = offer.action == "update"
        val same = offer.action == "same"
        val existingTitle = offer.existingTitle
        var title by remember { mutableStateOf(first.title) }
        var titleEdited by remember { mutableStateOf(false) }
        var user by remember { mutableStateOf(username) }
        var secret by remember { mutableStateOf(password) }
        var busy by remember { mutableStateOf(false) }
        var error by remember { mutableStateOf<String?>(null) }
        val userFocus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        if (live) {
            LaunchedEffect(Unit) {
                runCatching { userFocus.requestFocus() }
                keyboard?.show()
            }
            LaunchedEffect(user, secret) {
                if (asked == (user to secret)) return@LaunchedEffect
                delay(250)
                val fresh = runCatching { Session.work { capture.offer(user, secret) } }.getOrNull() ?: return@LaunchedEffect
                offer = fresh
                asked = user to secret
                if (fresh.action == "add" && !titleEdited) title = fresh.title
            }
        }
        val heading = when {
            same -> existingTitle ?: place
            update -> stringResource(R.string.update_password_q)
            else -> stringResource(R.string.save_login_q)
        }
        FormScreen(heading, onBack = { finish() }) {
            Text(
                when {
                    same -> stringResource(R.string.save_done_unchanged, existingTitle ?: place)
                    update -> stringResource(R.string.update_password_text, existingTitle ?: place)
                    else -> stringResource(R.string.save_login_text, existingTitle ?: place)
                },
                color = Palette.Dim,
                style = MaterialTheme.typography.bodyMedium,
            )
            if (!same && capture.claimed(this@SaveActivity)) {
                Text(
                    stringResource(R.string.save_claim_text, capture.appName.orEmpty(), placeOf(capture.pages.first())),
                    color = Palette.Warn,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            if (!update && !same) {
                KcField(title, { title = it; titleEdited = true }, stringResource(R.string.title))
                offer.url?.let { Text(it, color = Palette.Mute, style = MaterialTheme.typography.bodySmall) }
            }
            if (live || !update) {
                KcField(user, { user = it }, stringResource(R.string.username_or_email), Modifier.focusRequester(userFocus))
            }
            if (live) {
                Text(stringResource(R.string.save_username_missing), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            }
            KcField(secret, { secret = it; error = null }, stringResource(R.string.password), secret = true, mono = true, error = error)
            if (same) {
                PrimaryButton(stringResource(R.string.close), { finish() }, Modifier.fillMaxWidth())
            } else {
                PrimaryButton(
                    stringResource(if (update) R.string.update else R.string.save),
                    {
                        busy = true
                        scope.launch {
                            try {
                                if (live) {
                                    // The shown offer may lag the last keystroke: save only what the library offers for this input.
                                    val now = Session.work { capture.offer(user, secret) }
                                    if (now.action != offer.action || now.id != offer.id) {
                                        offer = now
                                        asked = user to secret
                                        if (now.action == "add" && !titleEdited) title = now.title
                                        busy = false
                                        return@launch
                                    }
                                }
                                val saved = Session.work { capture.save(title, user, secret) }
                                // App-only login gets the app's icon.
                                if (capture.pages.isEmpty()) dev.xacnio.keycove.LoginAppIcons.saved(this@SaveActivity, capture.packageName)
                                capture.linked(this@SaveActivity, saved)
                                Session.reload()
                                savedMessage(saved)?.let { Toast.makeText(this@SaveActivity, it, Toast.LENGTH_SHORT).show() }
                                finish()
                            } catch (failed: KeycoveException) {
                                error = failed.message
                                busy = false
                            }
                        }
                    },
                    Modifier.fillMaxWidth(),
                    // A new login on a never-save site can't be saved.
                    enabled = secret.isNotEmpty() && offer.action in SAVABLE,
                    busy = busy,
                )
            }
            QuietButton(stringResource(R.string.not_now), { finish() }, Modifier.fillMaxWidth(), color = Palette.Dim)
            val site = offer.site?.takeIf { it.isNotBlank() }
            if (offer.action == "add" && site != null) {
                QuietButton(
                    stringResource(R.string.never_save_here),
                    {
                        NeverSave.set(site, true)
                        Toast.makeText(this@SaveActivity, getString(R.string.never_save_added, site), Toast.LENGTH_SHORT).show()
                        finish()
                    },
                    Modifier.fillMaxWidth(),
                    color = Palette.Dim,
                )
            }
            // Excludes saving only; suggestions and the floating button stay.
            val app = capture.packageName?.takeIf { it.isNotBlank() && capture.pages.isEmpty() }
            if (offer.action == "add" && site == null && app != null) {
                QuietButton(
                    stringResource(R.string.excluded_never_for_app),
                    {
                        if (ExcludedApps.exclude(app, ExcludedApps.Part.Save)) {
                            Toast.makeText(this@SaveActivity, getString(R.string.excluded_save_added, place), Toast.LENGTH_SHORT).show()
                        }
                        finish()
                    },
                    Modifier.fillMaxWidth(),
                    color = Palette.Dim,
                )
            }
        }
    }

    /** Null when nothing was written. */
    private fun savedMessage(saved: SaveResult): String? {
        val title = saved.title.ifBlank { null } ?: return null
        return when (saved.action) {
            "added" -> getString(R.string.save_done_added, title)
            "updated" -> getString(R.string.save_done_updated, title)
            "unchanged" -> getString(R.string.save_done_unchanged, title)
            else -> null
        }
    }

    companion object {
        private val SAVABLE = setOf("add", "update")
        private const val EXTRA_DOMAIN = "domain"
        private const val EXTRA_SCHEME = "scheme"
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_USERNAME = "username"
        private const val EXTRA_PASSWORD = "password"

        fun intent(context: Context, form: Form): Intent =
            Intent(context, SaveActivity::class.java)
                .putExtra(EXTRA_DOMAIN, form.webDomain)
                .putExtra(EXTRA_SCHEME, form.webScheme)
                .putExtra(EXTRA_PACKAGE, form.packageName)
                .putExtra(EXTRA_USERNAME, form.username)
                .putExtra(EXTRA_PASSWORD, form.password)
    }
}

/** The page or else the app; the library counts the app only without pages. */
internal class Capture(val pages: List<String>, val packageName: String?, val appName: String?) {
    /** The page is only the app's word ([TrustedBrowsers]). */
    fun claimed(context: Context): Boolean = pages.isNotEmpty() && !TrustedBrowsers.isTrusted(context, packageName.orEmpty())

    /** The login's link to the app also remembers who signed the app. */
    fun linked(context: Context, saved: SaveResult) {
        saved.id?.let { AppLinking.remember(context, it, packageName, pages.firstOrNull()) }
    }

    fun offer(username: String, password: String): SaveOffer =
        saveOfferOn(pages, packageName, appName, username, password)

    /** Blank [title] uses the offered name. */
    fun save(title: String, username: String, password: String): SaveResult =
        saveCapturedOn(pages, packageName, appName, title, username, password, null)

    companion object {
        val NOTHING_TO_ASK = setOf("none", "never", "same")
    }
}
