// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.accessibility.KeycoveAccessibilityService.Target
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.autofill.FillCheck
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.autofill.placeName
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.FillQuestion
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.findLogins

/** [picker] until a login is picked, or [direct]; then the question about [at], if there is one. */
@Composable
internal fun AskThenFill(
    at: KeycoveAccessibilityService.Target,
    codes: Boolean,
    direct: Item?,
    onFill: (Item) -> Unit,
    onCancel: () -> Unit,
    picker: @Composable ((Item) -> Unit) -> Unit,
) {
    val context = LocalContext.current
    var asking by remember(direct) { mutableStateOf(direct) }
    val asked = asking
    val question = remember(asked) { asked?.let { FillCheck.question(context, it, at.packageName, at.page, codes, at.webPage, at.nested) } }
    when {
        asked == null -> picker { asking = it }
        question == null -> LaunchedEffect(asked) { onFill(asked) }
        else -> FillQuestion(question, asked, onFill = { FillCheck.agreed(question); onFill(asked) }, onCancel = {
            asking = null
            onCancel()
        })
    }
}

/** Floating button sheet: unlocks only, or picks a login to type into the form. */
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
        val at = Target.of(intent)
        val packageName = at.packageName
        val chosen = intent.getStringExtra(EXTRA_ITEM)
        val want = intent.getStringExtra(EXTRA_WANT)?.let(KeycoveAccessibilityService.Want::valueOf)
        val unlockOnly = intent.getBooleanExtra(EXTRA_UNLOCK_ONLY, false)
        val excludeBubble = intent.getBooleanExtra(EXTRA_EXCLUDE_BUBBLE, false)
        val place = placeName(this, packageName, at.place)
        val appName = appLabel(this, packageName)
        val prompt = if (excludeBubble) getString(R.string.excluded_unlock_to_hide, appName) else getString(R.string.unlock_to_fill, place)
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    UnlockedOr(this, prompt, compact = true) {
                        val state by Session.state.collectAsState()
                        if (excludeBubble) {
                            LaunchedEffect(Unit) {
                                if (ExcludedApps.exclude(packageName, ExcludedApps.Part.Bubble)) {
                                    Toast.makeText(this@PickerActivity, getString(R.string.excluded_hidden_toast, appName), Toast.LENGTH_SHORT).show()
                                }
                                finish()
                            }
                            return@UnlockedOr
                        }
                        if (unlockOnly) {
                            LaunchedEffect(Unit) {
                                KeycoveAccessibilityService.listWhenBack(at)
                                finish()
                            }
                            return@UnlockedOr
                        }
                        val matches = remember(state, at) {
                            if (state != VaultState.Unlocked) {
                                emptyList()
                            } else {
                                runCatching { findLogins(at.page, packageName) }.getOrDefault(emptyList())
                            }
                        }
                        val items by Session.itemList.collectAsState()
                        // Picked from the tab's list, which can't ask.
                        val direct = chosen?.let { id -> items.firstOrNull { it.id == id } }
                        AskThenFill(at, codes = want == KeycoveAccessibilityService.Want.Code, direct, onFill = { item ->
                            KeycoveAccessibilityService.fillWhenBack(at, item.id, want = want)
                            finish()
                        }, onCancel = { if (direct != null) close() }) { pick ->
                            PickerScreen(getString(R.string.fill_with_keycove), place, matches, onPick = pick, onClose = close)
                        }
                    }
                }
            }
        }
    }

    companion object {
        private const val EXTRA_ITEM = "item"
        private const val EXTRA_WANT = "want"
        private const val EXTRA_UNLOCK_ONLY = "unlock_only"
        private const val EXTRA_EXCLUDE_BUBBLE = "exclude_bubble"

        fun intent(
            context: Context,
            at: Target,
            unlockOnly: Boolean = false,
            excludeBubble: Boolean = false,
            itemId: String? = null,
            want: KeycoveAccessibilityService.Want? = null,
        ): Intent =
            at.into(Intent(context, PickerActivity::class.java))
                .putExtra(EXTRA_ITEM, itemId)
                .putExtra(EXTRA_WANT, want?.name)
                .putExtra(EXTRA_UNLOCK_ONLY, unlockOnly)
                .putExtra(EXTRA_EXCLUDE_BUBBLE, excludeBubble)
    }
}
