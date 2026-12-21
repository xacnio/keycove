package dev.xacnio.keycove.autofill

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.service.autofill.Dataset
import android.view.autofill.AutofillId
import android.view.autofill.AutofillManager
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.findLoginsOn
import uniffi.keycove_mobile.findOneTimeCodesOn

/**
 * Opened from an autofill suggestion: unlocks when needed, then fills the login the person
 * picks. With exactly one login for the site and [EXTRA_AUTO] set, it fills that one at once.
 */
class AutofillActivity : FragmentActivity() {
    private lateinit var form: Form

    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        form = formOf(intent)
        val auto = intent.getBooleanExtra(EXTRA_AUTO, false)
        val place = form.webDomain ?: appLabel(this, form.packageName)
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    val unlockText = if (form.isCodeOnly) R.string.otp_unlock_to_fill else R.string.unlock_to_fill
                    UnlockedOr(this, getString(unlockText, place), compact = true) {
                        val state by Session.state.collectAsState()
                        val matches = remember(state) { matches() }
                        LaunchedEffect(matches) {
                            if (auto && matches.size == 1) pick(matches[0])
                        }
                        if (!(auto && matches.size == 1)) {
                            if (form.isCodeOnly) {
                                PickerScreen(getString(R.string.otp_fill_title), place, matches, ::pick, close, pickable = { it.hasTotp && !it.trashed })
                            } else {
                                PickerScreen(getString(R.string.fill_with_keycove), place, matches, ::pick, close)
                            }
                        }
                    }
                }
            }
        }
    }

    private fun matches(): List<Item> = if (Session.state.value != VaultState.Unlocked) {
        emptyList()
    } else {
        runCatching {
            // The top page and the sign-in frame, ranked together by the library (the app counts
            // only without a page: the library's rule).
            if (form.isCodeOnly) findOneTimeCodesOn(form.pages, form.packageName) else findLoginsOn(form.pages, form.packageName)
        }.getOrDefault(emptyList())
    }

    private fun pick(item: Item) {
        val dataset: Dataset = Datasets.picked(this, form, item)
        // Picked for an app: the login remembers it.
        AppLinking.remember(this, item.id, form.packageName, form.pages.firstOrNull())
        setResult(RESULT_OK, Intent().putExtra(AutofillManager.EXTRA_AUTHENTICATION_RESULT, dataset))
        finish()
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_DOMAIN = "domain"
        private const val EXTRA_SCHEME = "scheme"
        private const val EXTRA_FRAME = "frame"
        private const val EXTRA_USERNAMES = "usernames"
        private const val EXTRA_PASSWORDS = "passwords"
        private const val EXTRA_CODES = "codes"
        private const val EXTRA_AUTO = "auto"

        fun intent(context: Context, form: Form, autoFill: Boolean): Intent =
            Intent(context, AutofillActivity::class.java)
                .putExtra(EXTRA_PACKAGE, form.packageName)
                .putExtra(EXTRA_DOMAIN, form.webDomain)
                .putExtra(EXTRA_SCHEME, form.webScheme)
                .putExtra(EXTRA_FRAME, form.framePage)
                .putParcelableArrayListExtra(EXTRA_USERNAMES, ArrayList(form.usernameIds))
                .putParcelableArrayListExtra(EXTRA_PASSWORDS, ArrayList(form.passwordIds))
                .putParcelableArrayListExtra(EXTRA_CODES, ArrayList(form.codeIds))
                .putExtra(EXTRA_AUTO, autoFill)

        @Suppress("DEPRECATION")
        private fun ids(intent: Intent, name: String): List<AutofillId> =
            if (Build.VERSION.SDK_INT >= 33) {
                intent.getParcelableArrayListExtra(name, AutofillId::class.java).orEmpty()
            } else {
                intent.getParcelableArrayListExtra<AutofillId>(name).orEmpty()
            }

        fun formOf(intent: Intent) = Form(
            packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty(),
            webDomain = intent.getStringExtra(EXTRA_DOMAIN),
            usernameIds = ids(intent, EXTRA_USERNAMES),
            passwordIds = ids(intent, EXTRA_PASSWORDS),
            username = null,
            password = null,
            codeIds = ids(intent, EXTRA_CODES),
            webScheme = intent.getStringExtra(EXTRA_SCHEME),
            framePage = intent.getStringExtra(EXTRA_FRAME),
        )
    }
}
