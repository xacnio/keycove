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

/**
 * The "Keycove" entry in the text-selection context menu (`ACTION_PROCESS_TEXT`): from any app,
 * select some text and tap Keycove to open the password list (the selection seeds the search).
 * Picking a login copies its password to the clipboard (cleared after a short while), so it can
 * be pasted where autofill and the floating button don't reach.
 */
class ProcessTextActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        // A short selection (a word like "github") helps find the login; a long passage does not.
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
