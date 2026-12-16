package dev.xacnio.keycove.autofill

import android.content.Context
import android.content.Intent
import android.os.Bundle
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
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.LoginInput
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins
import uniffi.keycove_mobile.saveLogin
import uniffi.keycove_mobile.siteName

/** "Save this login?" after a sign-in form was sent. Changes the password of a saved login with the same username. */
class SaveActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        val username = intent.getStringExtra(EXTRA_USERNAME).orEmpty()
        val password = intent.getStringExtra(EXTRA_PASSWORD).orEmpty()
        val appName = appLabel(this, packageName)
        val place = domain ?: appName
        setContent {
            KeycoveTheme {
                UnlockedOr(this, getString(R.string.unlock_to_save, place)) {
                    SaveForm(domain, packageName, appName, username, password)
                }
            }
        }
    }

    @Composable
    private fun SaveForm(domain: String?, packageName: String, appName: String, username: String, password: String) {
        val scope = rememberCoroutineScope()
        // The saved login with this username, if any: then this changes its password.
        val existing = remember {
            runCatching {
                findLogins(domain, packageName.takeIf { domain == null }).firstOrNull { item ->
                    item.subtitle.equals(username, ignoreCase = true) ||
                        credentials(item.id, false).username.equals(username, ignoreCase = true)
                }
            }.getOrNull()
        }
        val unchanged = remember { existing?.let { runCatching { credentials(it.id, false).password == password }.getOrNull() } == true }
        var title by remember { mutableStateOf(existing?.title ?: domain?.let { siteName(it) } ?: appName) }
        var user by remember { mutableStateOf(username) }
        var secret by remember { mutableStateOf(password) }
        var busy by remember { mutableStateOf(false) }
        var error by remember { mutableStateOf<String?>(null) }
        if (unchanged) {
            // Signed in with the saved password: nothing to save.
            LaunchedEffect(Unit) { finish() }
            return
        }
        FormScreen(stringResource(if (existing != null) R.string.update_password_q else R.string.save_login_q), onBack = { finish() }) {
            Text(
                stringResource(if (existing != null) R.string.update_password_text else R.string.save_login_text, domain ?: appName),
                color = Palette.Dim,
                style = MaterialTheme.typography.bodyMedium,
            )
            KcField(title, { title = it }, stringResource(R.string.title))
            KcField(user, { user = it }, stringResource(R.string.username_or_email))
            KcField(secret, { secret = it; error = null }, stringResource(R.string.password), secret = true, mono = true, error = error)
            PrimaryButton(
                stringResource(if (existing != null) R.string.update else R.string.save),
                {
                    busy = true
                    scope.launch {
                        try {
                            Session.work {
                                saveLogin(
                                    LoginInput(
                                        id = existing?.id,
                                        title = title,
                                        username = user,
                                        password = secret,
                                        url = domain,
                                        packageName = packageName.takeIf { domain == null },
                                        appName = appName.takeIf { domain == null },
                                        notes = null,
                                        totp = null,
                                    ),
                                )
                            }
                            Session.reload()
                            finish()
                        } catch (failed: KeycoveException) {
                            error = failed.message
                            busy = false
                        }
                    }
                },
                Modifier.fillMaxWidth(),
                enabled = secret.isNotEmpty(),
                busy = busy,
            )
            QuietButton(stringResource(R.string.not_now), { finish() }, Modifier.fillMaxWidth(), color = Palette.Dim)
        }
    }

    companion object {
        private const val EXTRA_DOMAIN = "domain"
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_USERNAME = "username"
        private const val EXTRA_PASSWORD = "password"

        fun intent(context: Context, form: Form): Intent = intent(context, form.webDomain, form.packageName, form.username, form.password)

        fun intent(context: Context, domain: String?, packageName: String, username: String?, password: String?): Intent =
            Intent(context, SaveActivity::class.java)
                .putExtra(EXTRA_DOMAIN, domain)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_USERNAME, username)
                .putExtra(EXTRA_PASSWORD, password)
    }
}
