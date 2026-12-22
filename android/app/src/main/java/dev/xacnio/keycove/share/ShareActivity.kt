// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.share

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.util.Patterns
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.MainActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.Shortcuts
import dev.xacnio.keycove.VaultState
import dev.xacnio.keycove.accessibility.AddLoginActivity
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.autofill.pageOf
import dev.xacnio.keycove.autofill.placeOf
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.ItemRow
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.Logo
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.UnlockedOr
import dev.xacnio.keycove.ui.glass
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.findLogins

/** Share target: lists saved logins for the shared page or app, or offers to add one. */
class ShareActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        // The subject is the page's own title: it can say anything, so it only counts without an address.
        val shared = SharedTarget.of(intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty())
            ?: SharedTarget.of(intent.getCharSequenceExtra(Intent.EXTRA_SUBJECT)?.toString().orEmpty())
        val place = shared?.page?.let(::placeOf) ?: shared?.packageName?.let { appLabel(this, it) }
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::finish) { close ->
                    if (shared == null || place == null) {
                        Message(stringResource(R.string.share_no_site), close)
                        return@BottomSheet
                    }
                    UnlockedOr(this, getString(R.string.share_unlock, place), compact = true) {
                        val state by Session.state.collectAsState()
                        val matches = remember(state) {
                            if (state != VaultState.Unlocked) {
                                emptyList()
                            } else {
                                Session.touch()
                                runCatching { findLogins(shared.page, shared.packageName) }.getOrDefault(emptyList())
                                    .filter { it.kind == "login" }
                            }
                        }
                        Logins(place, matches, onOpen = ::open, onCopy = ::copyPassword, onAdd = { add(shared) }, onClose = close)
                    }
                }
            }
        }
    }

    /** Unlocks there first if the vault locked meanwhile. */
    private fun open(item: Item) {
        startActivity(Shortcuts.intent(this, "detail:${item.id}"))
        finish()
    }

    private fun copyPassword(item: Item) {
        val login = try {
            credentials(item.id, true)
        } catch (failed: KeycoveException) {
            Toast.makeText(this, failed.message, Toast.LENGTH_SHORT).show()
            return
        }
        Session.touch()
        if (login.password.isNotEmpty()) {
            Clipboard.copy(this, "Password", login.password, secret = true)
            Toast.makeText(this, R.string.password_copied, Toast.LENGTH_SHORT).show()
        }
        finish()
    }

    private fun add(shared: SharedTarget) {
        startActivity(AddLoginActivity.forShare(this, shared.packageName, shared.page))
        finish()
    }

    @Composable
    private fun Logins(place: String, matches: List<Item>, onOpen: (Item) -> Unit, onCopy: (Item) -> Unit, onAdd: () -> Unit, onClose: () -> Unit) {
        Column(Modifier.fillMaxSize().navigationBarsPadding()) {
            Header(
                stringResource(R.string.share_logins_title, place),
                if (matches.isEmpty()) null else stringResource(R.string.share_logins_subtitle),
                onClose,
            )
            LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp)) {
                if (matches.isEmpty()) {
                    item {
                        Text(
                            stringResource(R.string.share_none, place),
                            color = Palette.Mute,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.padding(12.dp),
                        )
                    }
                }
                items(matches, key = { it.id }) { item ->
                    Box(Modifier.padding(vertical = 3.dp).glass(RoundedCornerShape(14.dp))) {
                        ItemRow(
                            item,
                            trailing = {
                                IconButton(onClick = { onCopy(item) }) {
                                    Icon(Icons.Outlined.ContentCopy, stringResource(R.string.home_copy_password), tint = Palette.Dim)
                                }
                            },
                        ) { onOpen(item) }
                    }
                }
            }
            val label = stringResource(R.string.edge_add_login, place)
            Column(Modifier.fillMaxWidth().padding(16.dp)) {
                if (matches.isEmpty()) {
                    PrimaryButton(label, onAdd, Modifier.fillMaxWidth())
                } else {
                    QuietButton(label, onAdd, Modifier.fillMaxWidth())
                }
            }
        }
    }

    @Composable
    private fun Header(title: String, subtitle: String?, onClose: () -> Unit) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 4.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Logo(30)
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                if (!subtitle.isNullOrBlank()) Text(subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
            IconButton(onClick = onClose) { Icon(Icons.Outlined.Close, stringResource(R.string.close), tint = Palette.Dim) }
        }
    }

    @Composable
    private fun Message(text: String, onClose: () -> Unit) {
        Column(Modifier.fillMaxSize().navigationBarsPadding()) {
            Header(getString(R.string.app_name), null, onClose)
            Column(Modifier.fillMaxWidth().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                PrimaryButton(stringResource(R.string.close), onClose, Modifier.fillMaxWidth())
            }
        }
    }
}

/**
 * The shared web address (bare hosts as https), or the package when it is a Play Store link. With
 * several addresses the last counts: browsers put the page's title first and the address after it.
 */
internal class SharedTarget private constructor(val page: String?, val packageName: String?) {
    companion object {
        private val PLAY_HOSTS = setOf("play.google.com", "market.android.com")

        fun of(text: String): SharedTarget? {
            if (text.isBlank()) return null
            val addresses = addresses(text)
            // Prefer an address written with a scheme over a word that looks like a domain.
            val written = addresses.lastOrNull { it.contains("://") } ?: addresses.lastOrNull() ?: return null
            // A store link names the app, not the store's site.
            playPackage(written)?.let { return SharedTarget(null, it) }
            val page = pageOf(if (written.contains("://")) written else "https://$written") ?: return null
            return SharedTarget(page, null)
        }

        /** Only http and https keep their scheme. */
        private fun addresses(text: String): List<String> {
            val found = mutableListOf<Pair<Int, String>>()
            // `market://` isn't a web address but still names an app.
            Regex("""market://details\?\S+""").findAll(text).forEach { found += it.range.first to it.value }
            val matcher = Patterns.WEB_URL.matcher(text)
            while (matcher.find()) {
                val address = matcher.group().trimEnd('.', ',', ';', ':', '!', '?', ')', ']', '"', '\'')
                val scheme = address.substringBefore("://", "").lowercase()
                if (scheme.isEmpty() || scheme == "http" || scheme == "https") found += matcher.start() to address
            }
            return found.sortedBy { it.first }.map { it.second }
        }

        /** `play.google.com/store/apps/details?id=…` or `market://details?id=…`. */
        private fun playPackage(address: String): String? {
            val uri = runCatching { Uri.parse(if (address.contains("://")) address else "https://$address") }.getOrNull() ?: return null
            val store = when (uri.scheme?.lowercase()) {
                "market" -> uri.host == "details"
                "http", "https" -> uri.host?.lowercase() in PLAY_HOSTS && uri.path.orEmpty().trimEnd('/').endsWith("/apps/details") ||
                    uri.host?.lowercase() == "market.android.com" && uri.path.orEmpty().trimEnd('/') == "/details"
                else -> false
            }
            if (!store) return null
            val id = runCatching { uri.getQueryParameter("id") }.getOrNull()?.trim() ?: return null
            return id.takeIf { PACKAGE.matches(it) }
        }

        private val PACKAGE = Regex("""[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+""")
    }
}
