package app.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import app.keycove.R
import app.keycove.Session
import app.keycove.VaultState
import app.keycove.autofill.appLabel
import app.keycove.keycoveWindow
import app.keycove.ui.KeycoveTheme
import app.keycove.ui.PickerScreen
import app.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.findLogins

/** Opened by the floating button: unlock if needed, pick a login, and it is typed into the form. */
class PickerActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        show(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        show(intent)
    }

    private fun show(intent: Intent) {
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        val place = domain ?: appLabel(this, packageName)
        setContent {
            KeycoveTheme {
                UnlockedOr(this, getString(R.string.unlock_to_fill, place)) {
                    val state by Session.state.collectAsState()
                    val matches = remember(state, packageName, domain) {
                        if (state != VaultState.Unlocked) {
                            emptyList()
                        } else {
                            runCatching { findLogins(domain, packageName.takeIf { domain == null }) }.getOrDefault(emptyList())
                        }
                    }
                    PickerScreen(getString(R.string.fill_with_keycove), place, matches, onPick = { item ->
                        KeycoveAccessibilityService.fillWhenBack(packageName, domain, item.id)
                        finish()
                    }) { finish() }
                }
            }
        }
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_DOMAIN = "domain"

        fun intent(context: Context, packageName: String, domain: String?): Intent =
            Intent(context, PickerActivity::class.java)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_DOMAIN, domain)
    }
}
