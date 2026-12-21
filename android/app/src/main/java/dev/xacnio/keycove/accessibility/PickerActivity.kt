// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.autofill.placeOf
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.PickerScreen
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.findLogins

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
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        // `scheme://host` or bare host; null in an app.
        val page = intent.getStringExtra(EXTRA_PAGE)
        val unlockOnly = intent.getBooleanExtra(EXTRA_UNLOCK_ONLY, false)
        val excludeBubble = intent.getBooleanExtra(EXTRA_EXCLUDE_BUBBLE, false)
        val place = page?.let { placeOf(it) } ?: appLabel(this, packageName)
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
                                KeycoveAccessibilityService.listWhenBack(packageName, page)
                                finish()
                            }
                            return@UnlockedOr
                        }
                        val matches = remember(state, packageName, page) {
                            if (state != VaultState.Unlocked) {
                                emptyList()
                            } else {
                                runCatching { findLogins(page, packageName) }.getOrDefault(emptyList())
                            }
                        }
                        PickerScreen(getString(R.string.fill_with_keycove), place, matches, onPick = { item ->
                            KeycoveAccessibilityService.fillWhenBack(packageName, page, item.id)
                            finish()
                        }, onClose = close)
                    }
                }
            }
        }
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_PAGE = "page"
        private const val EXTRA_UNLOCK_ONLY = "unlock_only"
        private const val EXTRA_EXCLUDE_BUBBLE = "exclude_bubble"

        fun intent(context: Context, packageName: String, page: String?, unlockOnly: Boolean = false, excludeBubble: Boolean = false): Intent =
            Intent(context, PickerActivity::class.java)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_PAGE, page)
                .putExtra(EXTRA_UNLOCK_ONLY, unlockOnly)
                .putExtra(EXTRA_EXCLUDE_BUBBLE, excludeBubble)
    }
}
