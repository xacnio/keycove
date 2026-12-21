package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.autofill.placeOf
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins

/**
 * The "Passwords" Quick Settings tile's bottom sheet ([PasswordsTileService]), over whatever app
 * was in front, for the forms autofill and the floating button don't reach. With the
 * accessibility service on, it knows that app (and the site, in a browser): its logins come first,
 * and the one picked is typed into the form once the sheet closes (the password is copied when
 * there is no field to type into). Without the service, any login can be searched and its
 * password is copied.
 */
class QuickPickActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        show()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        show()
    }

    private fun show() {
        // Read once, as the sheet opens: Keycove itself is in front from now on.
        val front = KeycoveAccessibilityService.inFront()
        val fills = KeycoveAccessibilityService.running && front != null
        val place = front?.let { it.page?.let(::placeOf) ?: appLabel(this, it.packageName) }
        // As the floating button's list names it when it fills; a list to copy from otherwise.
        val title = getString(if (fills) R.string.fill_with_keycove else R.string.process_text_title)
        val subtitle = if (fills) place else getString(R.string.process_text_subtitle)
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    UnlockedOr(this, getString(R.string.quick_pick_unlock), compact = true) {
                        val state by Session.state.collectAsState()
                        val matches = remember(state, front) {
                            if (state != VaultState.Unlocked || front == null) {
                                emptyList()
                            } else {
                                runCatching { findLogins(front.page, front.packageName) }.getOrDefault(emptyList())
                            }
                        }
                        PickerScreen(title, subtitle, matches, onPick = { item ->
                            if (fills && front != null) {
                                KeycoveAccessibilityService.fillWhenBack(front.packageName, front.page, item.id, copyUnfilled = true)
                            } else {
                                copyPassword(item.id)
                            }
                            finish()
                        }, onClose = close, addLabel = place?.let { getString(R.string.edge_add_login, it) }, onAdd = front?.let { at ->
                            {
                                // A new login for the app (or site) in front, in the same sheet over it.
                                startActivity(AddLoginActivity.intent(this, at.packageName, at.page, null))
                                finish()
                            }
                        })
                    }
                }
            }
        }
    }

    private fun copyPassword(itemId: String) {
        val login = try {
            credentials(itemId, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        if (login.password.isNotEmpty()) {
            Clipboard.copy(this, "Password", login.password, secret = true)
            Toast.makeText(this, R.string.password_copied, Toast.LENGTH_SHORT).show()
        }
    }

    companion object {
        fun intent(context: Context): Intent =
            Intent(context, QuickPickActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
