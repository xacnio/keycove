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

/**
 * "Save this login?" after a sign-in form was sent. What to offer is the library's decision
 * (`saveOfferOn`, the same rule as the iPhone and the desktop's browser bridge): a saved login for
 * the page (the top page or the sign-in frame) or app with the same username (trimmed, any case)
 * gets the new password, otherwise a new login is offered unless its site is on the vault's
 * never-save list; the same password asks nothing. What the save did shows as a toast.
 */
class SaveActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        // The top page, then the frame the fields were in: ranked together, as filling ranks them.
        val pages = listOfNotNull(pageOf(intent.getStringExtra(EXTRA_SCHEME), domain), intent.getStringExtra(EXTRA_FRAME)).distinct()
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        val username = intent.getStringExtra(EXTRA_USERNAME).orEmpty()
        val password = intent.getStringExtra(EXTRA_PASSWORD).orEmpty()
        val appName = appLabel(this, packageName)
        val place = domain ?: appName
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
            // Nothing new to keep (signed in with the saved password, or a new login on a site never
            // to save on, or in an app excluded from saving).
            LaunchedEffect(Unit) { finish() }
            return
        }
        // No username was seen (a password-only screen): the person types it, and what to offer is
        // asked again as they type, since a username can turn a new login into an update and back.
        val live = username.isBlank()
        var offer by remember { mutableStateOf(first) }
        // The input [offer] was asked for; while the person types it lags behind.
        var asked by remember { mutableStateOf(username to password) }
        val update = offer.action == "update"
        val same = offer.action == "same"
        // An update changes only the password; the login keeps its name, shown here.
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
                // The login already has this password: nothing to save.
                PrimaryButton(stringResource(R.string.close), { finish() }, Modifier.fillMaxWidth())
            } else {
                PrimaryButton(
                    stringResource(if (update) R.string.update else R.string.save),
                    {
                        busy = true
                        scope.launch {
                            try {
                                if (live) {
                                    // What is shown may lag the last keystroke: save only what the
                                    // library offers for this input, else show that first.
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
                                // Saved for an app (no page): it takes the app's icon.
                                if (capture.pages.isEmpty()) dev.xacnio.keycove.LoginAppIcons.saved(this@SaveActivity, capture.packageName)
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
                    // A new login on a never-save site (typed into an update's place) can't be saved.
                    enabled = secret.isNotEmpty() && offer.action in SAVABLE,
                    busy = busy,
                )
            }
            QuietButton(stringResource(R.string.not_now), { finish() }, Modifier.fillMaxWidth(), color = Palette.Dim)
            // A new login on a site: never offer to save on it again (the desktop's "Never ask on this site").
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
            // A new login in an app (no page): never offer to save in that app again (Settings ›
            // Autofill › Excluded apps; its suggestions and floating button stay).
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

    /** What the save did, as a toast; null when nothing was written. */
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
        /** Offers the save button carries out. */
        private val SAVABLE = setOf("add", "update")
        private const val EXTRA_DOMAIN = "domain"
        private const val EXTRA_SCHEME = "scheme"
        private const val EXTRA_FRAME = "frame"
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_USERNAME = "username"
        private const val EXTRA_PASSWORD = "password"

        fun intent(context: Context, form: Form): Intent =
            Intent(context, SaveActivity::class.java)
                .putExtra(EXTRA_DOMAIN, form.webDomain)
                .putExtra(EXTRA_SCHEME, form.webScheme)
                .putExtra(EXTRA_FRAME, form.framePage)
                .putExtra(EXTRA_PACKAGE, form.packageName)
                .putExtra(EXTRA_USERNAME, form.username)
                .putExtra(EXTRA_PASSWORD, form.password)
    }
}

/**
 * Where a sign-in happened, as the library's save offer wants it: the pages (the top page, then
 * the frame the fields are in; `scheme://host` or a bare host), else the app's package and name
 * (the library counts the app only without pages). The never-save list is the vault's.
 */
internal class Capture(val pages: List<String>, val packageName: String?, private val appName: String?) {
    fun offer(username: String, password: String): SaveOffer =
        saveOfferOn(pages, packageName, appName, username, password)

    /** Saves the offer (a new login named [title], blank for the offered name, or the new password). */
    fun save(title: String, username: String, password: String): SaveResult =
        saveCapturedOn(pages, packageName, appName, title, username, password, null)

    companion object {
        /** Offers that ask nothing: none, a new login on a never-save site, the same password. */
        val NOTHING_TO_ASK = setOf("none", "never", "same")
    }
}
