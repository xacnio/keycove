package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.findLogins

/**
 * The floating button's bottom sheet, over the app it was shown in. Either only unlocks the
 * vault (the button's own list then opens again by the form), or lists every login to pick one,
 * which is typed into the form.
 */
class PickerActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        show(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        show(intent)
    }

    private fun show(intent: Intent) {
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        val domain = intent.getStringExtra(EXTRA_DOMAIN)
        val unlockOnly = intent.getBooleanExtra(EXTRA_UNLOCK_ONLY, false)
        val place = domain ?: appLabel(this, packageName)
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    UnlockedOr(this, getString(R.string.unlock_to_fill, place), compact = true) {
                        val state by Session.state.collectAsState()
                        if (unlockOnly) {
                            LaunchedEffect(Unit) {
                                KeycoveAccessibilityService.listWhenBack(packageName, domain)
                                finish()
                            }
                            return@UnlockedOr
                        }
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
                        }, onClose = close)
                    }
                }
            }
        }
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_DOMAIN = "domain"
        private const val EXTRA_UNLOCK_ONLY = "unlock_only"

        fun intent(context: Context, packageName: String, domain: String?, unlockOnly: Boolean = false): Intent =
            Intent(context, PickerActivity::class.java)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_DOMAIN, domain)
                .putExtra(EXTRA_UNLOCK_ONLY, unlockOnly)
    }
}
