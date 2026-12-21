// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials

/** `ACTION_PROCESS_TEXT` entry: the selection seeds the search, the pick copies the password. */
class ProcessTextActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        // Only short selections help the search.
        val selection = intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString().orEmpty().trim()
        val query = selection.takeIf { it.isNotEmpty() && it.length <= 40 && '\n' !in it }.orEmpty()
        val copied = getString(R.string.password_copied)
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    UnlockedOr(this, getString(R.string.process_text_unlock), compact = true) {
                        PickerScreen(
                            getString(R.string.process_text_title),
                            getString(R.string.process_text_subtitle),
                            matches = emptyList(),
                            initialQuery = query,
                            onPick = { item ->
                                val login = try {
                                    credentials(item.id, true)
                                } catch (failed: KeycoveException) {
                                    Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
                                    return@PickerScreen
                                }
                                Session.touch()
                                if (login.password.isNotEmpty()) {
                                    Clipboard.copy(this, "Password", login.password, secret = true)
                                    Toast.makeText(this, copied, Toast.LENGTH_SHORT).show()
                                }
                                finish()
                            },
                            onClose = close,
                        )
                    }
                }
            }
        }
    }
}
