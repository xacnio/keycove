// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Android
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.LoginAppIcons
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.Logo
import dev.xacnio.keycove.ui.NewLoginScreen
import dev.xacnio.keycove.ui.OverlayHost
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.PrimaryButton
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.UnlockedOr
import dev.xacnio.keycove.ui.item.Banner
import dev.xacnio.keycove.ui.item.GeneratorChoices
import dev.xacnio.keycove.ui.item.SaveOutcome
import dev.xacnio.keycove.ui.item.saveForm
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.AppLinkInput
import uniffi.keycove_mobile.FormProblem
import uniffi.keycove_mobile.ItemInput
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.generatePasswordWith
import uniffi.keycove_mobile.newItem
import uniffi.keycove_mobile.tidyItem

/**
 * Quick "Add login" sheet over the current app. Once saved, the login is typed into the form
 * ([KeycoveAccessibilityService.fillWhenBack]). [forShare] has no form to fill.
 */
class AddLoginActivity : FragmentActivity() {
    private var full by mutableStateOf<ItemInput?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        // `scheme://host` or bare host; null in an app.
        val page = intent.getStringExtra(EXTRA_PAGE)
        val username = intent.getStringExtra(EXTRA_USERNAME).orEmpty()
        val fills = intent.getBooleanExtra(EXTRA_FILL, true)
        val appName = appLabel(this, packageName)
        val site = page?.let(::siteName)
        val place = site ?: appName
        val prompt = getString(R.string.unlock_to_save, place)
        val done = { saved: String? -> finishWith(saved, packageName, page, fills) }
        // Set by "More fields"; the editor opens once the sheet is gone.
        var handOff: ItemInput? = null
        setContent {
            KeycoveTheme {
                val editing = full
                if (editing != null) {
                    OverlayHost {
                        UnlockedOr(this, prompt) {
                            NewLoginScreen(editing, done)
                        }
                    }
                    return@KeycoveTheme
                }
                BottomSheet(onClosed = { handOff?.let { full = it } ?: finish() }) { close ->
                    UnlockedOr(this, prompt, compact = true) {
                        val preset = remember {
                            runCatching { preset(packageName, page, site, appName, username).let { runCatching { tidyItem(it) }.getOrDefault(it) } }.getOrNull()
                        }
                        if (preset == null) {
                            // Should never happen.
                            LaunchedEffect(Unit) { finish() }
                            return@UnlockedOr
                        }
                        QuickAdd(
                            place = place,
                            preset = preset,
                            onSaved = done,
                            onMore = { form ->
                                handOff = form
                                close()
                            },
                            onClose = close,
                        )
                    }
                }
            }
        }
    }

    /** [saved] null when the editor was left. */
    private fun finishWith(saved: String?, packageName: String, page: String?, fills: Boolean) {
        if (saved != null) {
            if (page == null) LoginAppIcons.saved(this, packageName)
            KeycoveAccessibilityService.loginAdded()
            if (fills) {
                KeycoveAccessibilityService.fillWhenBack(packageName, page, saved)
            } else {
                val title = Session.itemList.value.firstOrNull { it.id == saved }?.title
                if (!title.isNullOrBlank()) {
                    Toast.makeText(this, getString(R.string.save_done_added, title), Toast.LENGTH_SHORT).show()
                }
            }
        }
        finish()
    }

    @Composable
    private fun QuickAdd(
        place: String,
        preset: ItemInput,
        onSaved: (String) -> Unit,
        onMore: (ItemInput) -> Unit,
        onClose: () -> Unit,
    ) {
        val scope = rememberCoroutineScope()
        var title by remember { mutableStateOf(preset.title) }
        var user by remember { mutableStateOf(preset.username) }
        var password by remember { mutableStateOf(preset.password) }
        // Kept in the generator history once used.
        var generated by remember { mutableStateOf<String?>(null) }
        var busy by remember { mutableStateOf(false) }
        var error by remember { mutableStateOf<String?>(null) }
        var problem by remember { mutableStateOf<FormProblem?>(null) }
        val userFocus = remember { FocusRequester() }
        if (preset.username.isBlank()) LaunchedEffect(Unit) { runCatching { userFocus.requestFocus() } }

        fun form(): ItemInput = preset.copy(title = title, username = user, password = password)
        fun edited() {
            error = null
            problem = null
        }
        fun keepGenerated() {
            generated?.takeIf { it == password }?.let(GeneratorChoices::remember)
        }
        fun save() {
            if (busy) return
            busy = true
            edited()
            val current = form()
            scope.launch {
                try {
                    when (val outcome = saveForm(current)) {
                        is SaveOutcome.Refused -> {
                            problem = outcome.problem
                            error = outcome.problem.message
                            busy = false
                        }
                        is SaveOutcome.Saved -> {
                            keepGenerated()
                            onSaved(outcome.id)
                        }
                    }
                } catch (failed: KeycoveException) {
                    error = failed.message
                    busy = false
                }
            }
        }
        val marked = { key: String -> problem?.takeIf { it.key == key }?.message }
        val shownElsewhere = problem?.key?.let { it in QUICK_FIELDS } == true

        Column(Modifier.fillMaxSize().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Logo(30)
                Column(Modifier.weight(1f).padding(start = 12.dp)) {
                    Text(stringResource(R.string.edge_add_login, place), style = MaterialTheme.typography.titleMedium)
                    val target = preset.urls.firstOrNull() ?: preset.apps.firstOrNull()?.id
                    if (!target.isNullOrBlank()) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(
                                if (preset.urls.isNotEmpty()) Icons.Outlined.Language else Icons.Outlined.Android,
                                null,
                                Modifier.size(14.dp),
                                tint = Palette.Mute,
                            )
                            Text(
                                target,
                                color = Palette.Mute,
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(start = 4.dp),
                            )
                        }
                    }
                }
                IconButton(onClick = onClose) { Icon(Icons.Outlined.Close, stringResource(R.string.close), tint = Palette.Dim) }
            }
            Column(
                Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                KcField(title, { title = it; edited() }, stringResource(R.string.title), error = marked("title"))
                KcField(
                    user,
                    { user = it; edited() },
                    stringResource(R.string.username_or_email),
                    Modifier.focusRequester(userFocus),
                    error = marked("username"),
                )
                KcField(
                    password,
                    { password = it; edited() },
                    stringResource(R.string.password),
                    secret = true,
                    mono = true,
                    imeAction = androidx.compose.ui.text.input.ImeAction.Done,
                    onDone = { if (user.isNotBlank() || password.isNotEmpty()) save() },
                    error = marked("password"),
                    actions = {
                        IconButton(onClick = {
                            val made = runCatching { generatePasswordWith(GeneratorChoices.load()) }.getOrDefault("")
                            if (made.isNotEmpty()) {
                                password = made
                                generated = made
                                edited()
                            }
                        }) {
                            Icon(Icons.Outlined.AutoAwesome, stringResource(R.string.generate), tint = Palette.AccentText)
                        }
                    },
                )
            }
            Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                error?.takeIf { !shownElsewhere }?.let { Banner(it, Palette.Danger, Icons.Outlined.ErrorOutline) }
                PrimaryButton(
                    stringResource(R.string.save),
                    ::save,
                    Modifier.fillMaxWidth(),
                    enabled = user.isNotBlank() || password.isNotEmpty(),
                    busy = busy,
                )
                QuietButton(
                    stringResource(R.string.add_login_more_fields),
                    {
                        if (!busy) {
                            keepGenerated()
                            onMore(form())
                        }
                    },
                    Modifier.fillMaxWidth(),
                    color = Palette.Dim,
                )
            }
        }
    }

    private fun preset(packageName: String, page: String?, site: String?, appName: String, username: String): ItemInput {
        val start = newItem("login")
        return if (page != null) {
            val url = if (page.contains("://")) page else "https://$page"
            start.copy(title = site ?: page, urls = listOf(url), username = username)
        } else {
            // Same shape as the library's `capture`.
            val apps = if (packageName.isBlank()) emptyList() else listOf(AppLinkInput("android", packageName, "", appName))
            start.copy(title = appName, apps = apps, username = username)
        }
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_PAGE = "page"
        private const val EXTRA_USERNAME = "username"
        private const val EXTRA_FILL = "fill"

        private val QUICK_FIELDS = setOf("title", "username", "password")

        fun intent(context: Context, packageName: String, page: String?, username: String?): Intent =
            Intent(context, AddLoginActivity::class.java)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_PAGE, page)
                .putExtra(EXTRA_USERNAME, username)

        fun forShare(context: Context, packageName: String?, page: String?): Intent =
            intent(context, packageName.orEmpty(), page, null).putExtra(EXTRA_FILL, false)
    }
}

/** Registrable domain (`accounts.google.com` → `google.com`). */
internal fun siteName(page: String): String =
    runCatching { uniffi.keycove_mobile.siteDomain(page) }.getOrNull()?.takeIf { it.isNotBlank() }
        ?: dev.xacnio.keycove.autofill.placeOf(page)
