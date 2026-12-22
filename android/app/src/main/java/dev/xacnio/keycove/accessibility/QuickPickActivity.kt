// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.autofill.placeName
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins

/**
 * Quick Settings tile sheet. With the accessibility service on, the front app's logins come first
 * and the pick is typed into the form; otherwise the password is copied.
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
        // Read once: Keycove is in front from now on.
        val front = KeycoveAccessibilityService.inFront()
        val fills = KeycoveAccessibilityService.running && front != null
        val place = front?.let { placeName(this, it.packageName, it.place) }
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
                        val picker: @Composable ((Item) -> Unit) -> Unit = { pick ->
                            PickerScreen(title, subtitle, matches, onPick = pick, onClose = close, addLabel = place?.let { getString(R.string.edge_add_login, it) }, onAdd = front?.let { at ->
                                {
                                    startActivity(AddLoginActivity.intent(this, at, null))
                                    finish()
                                }
                            })
                        }
                        if (fills && front != null) {
                            AskThenFill(front, codes = false, direct = null, onFill = { item ->
                                KeycoveAccessibilityService.fillWhenBack(front, item.id, copyUnfilled = true)
                                finish()
                            }, onCancel = {}, picker)
                        } else {
                            picker { item ->
                                copyPassword(item.id)
                                finish()
                            }
                        }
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
