package dev.xacnio.keycove.ui

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material.icons.outlined.Handyman
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Password
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Translate
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.settings.AppearancePage
import dev.xacnio.keycove.ui.settings.AutofillPage
import dev.xacnio.keycove.ui.settings.Chevron
import dev.xacnio.keycove.ui.settings.DangerGroup
import dev.xacnio.keycove.ui.settings.Hue
import dev.xacnio.keycove.ui.settings.PageIntro
import dev.xacnio.keycove.ui.settings.RowDivider
import dev.xacnio.keycove.ui.settings.SecurityPage
import dev.xacnio.keycove.ui.settings.SettingRow
import dev.xacnio.keycove.ui.settings.SettingsGroup
import dev.xacnio.keycove.ui.settings.SettingsPage
import dev.xacnio.keycove.ui.settings.SyncPage
import dev.xacnio.keycove.ui.settings.ToolsPage
import dev.xacnio.keycove.ui.settings.ToolsState
import dev.xacnio.keycove.ui.settings.autofillSummary
import dev.xacnio.keycove.ui.settings.rememberToolsState
import dev.xacnio.keycove.ui.settings.securitySummary
import dev.xacnio.keycove.ui.settings.toolsSummary
import uniffi.keycove_mobile.deleteVault

/**
 * Settings: a home of categories, each opening its own page (`autofill`, `security`, `sync`,
 * `appearance`, `tools`). System back closes a page before it leaves Settings.
 * [onOpen] opens a tool by its route: `generator`, `audit`, `section`, `trash`.
 */
@Composable
fun SettingsScreen(onBack: () -> Unit, onOpen: (String) -> Unit = {}) {
    var page by rememberSaveable { mutableStateOf<String?>(null) }
    val up: () -> Unit = { if (page != null) page = null else onBack() }
    BackHandler(onBack = up)

    val context = LocalContext.current
    val toast = rememberToast(context)
    var refresh by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        refresh++
        onPauseOrDispose { }
    }
    val autofill = remember(refresh) { Features.autofillOn(context) }
    val accessibility = remember(refresh) { Features.accessibilityOn(context) }
    val tools = rememberToolsState(refresh)
    // Each page keeps its scroll while another is open.
    val pages = rememberSaveableStateHolder()

    Backdrop {
        AnimatedContent(
            page,
            transitionSpec = {
                if (targetState != null) {
                    (slideInHorizontally { it / 5 } + fadeIn()) togetherWith (slideOutHorizontally { -it / 5 } + fadeOut())
                } else {
                    (slideInHorizontally { -it / 5 } + fadeIn()) togetherWith (slideOutHorizontally { it / 5 } + fadeOut())
                }
            },
            label = "settings page",
        ) { shown ->
            pages.SaveableStateProvider(shown ?: "home") {
                SettingsPage(pageTitle(shown), onBack = up) {
                    when (shown) {
                        "autofill" -> AutofillPage(autofill, accessibility)
                        "security" -> SecurityPage(tools, onOpen)
                        "sync" -> SyncPage(toast)
                        "appearance" -> AppearancePage(toast)
                        "tools" -> ToolsPage(tools, onOpen)
                        else -> SettingsHome(autofill, accessibility, tools) { page = it }
                    }
                }
            }
        }
    }
}

@Composable
private fun pageTitle(page: String?): String = stringResource(
    when (page) {
        "autofill" -> R.string.settings_autofill
        "security" -> R.string.section_security
        "sync" -> R.string.settings_sync_backup
        "appearance" -> R.string.section_appearance
        "tools" -> R.string.home_tools
        else -> R.string.settings
    },
)

@Composable
private fun SettingsHome(autofill: Boolean, accessibility: Boolean, tools: ToolsState, onPage: (String) -> Unit) {
    val context = LocalContext.current
    var confirmRemove by remember { mutableStateOf(false) }

    PageIntro(stringResource(R.string.settings_home_intro))
    SettingsGroup(null) {
        CategoryRow(Icons.Outlined.Password, Hue.Autofill, stringResource(R.string.settings_autofill), autofillSummary(autofill, accessibility)) {
            onPage("autofill")
        }
        RowDivider(70.dp)
        CategoryRow(Icons.Outlined.Shield, Hue.Security, stringResource(R.string.section_security), securitySummary()) {
            onPage("security")
        }
        RowDivider(70.dp)
        CategoryRow(Icons.Outlined.CloudSync, Hue.Sync, stringResource(R.string.settings_sync_backup), syncSummary()) {
            onPage("sync")
        }
        RowDivider(70.dp)
        CategoryRow(Icons.Outlined.Palette, Hue.Appearance, stringResource(R.string.section_appearance), lookSummary()) {
            onPage("appearance")
        }
        RowDivider(70.dp)
        CategoryRow(Icons.Outlined.Handyman, Hue.Tools, stringResource(R.string.home_tools), toolsSummary(tools)) {
            onPage("tools")
        }
    }

    SettingsGroup(stringResource(R.string.settings_app)) {
        // Android 13+ keeps a language per app in its own settings (res/xml/locales_config.xml).
        val perApp = Build.VERSION.SDK_INT >= 33
        val locale = LocalConfiguration.current.locales[0]
        val language = locale.getDisplayLanguage(locale).replaceFirstChar { it.titlecase(locale) }
        CategoryRow(
            Icons.Outlined.Translate,
            Hue.Language,
            stringResource(R.string.settings_language),
            if (perApp) language else stringResource(R.string.settings_language_system, language),
        ) {
            val intent = if (perApp) {
                Intent(Settings.ACTION_APP_LOCALE_SETTINGS, Uri.parse("package:${context.packageName}"))
            } else {
                Intent(Settings.ACTION_LOCALE_SETTINGS)
            }
            runCatching { context.startActivity(intent) }
        }
        RowDivider(70.dp)
        SettingRow(
            "Keycove",
            stringResource(R.string.settings_version, BuildConfig.VERSION_NAME),
            Icons.Outlined.Info,
            Hue.About,
            solid = true,
            badge = 40.dp,
        )
    }

    DangerGroup(stringResource(R.string.settings_danger)) {
        SettingRow(
            stringResource(R.string.remove_vault),
            stringResource(R.string.remove_vault_text),
            Icons.Outlined.DeleteForever,
            Palette.Danger,
            titleColor = Palette.Danger,
            onClick = { confirmRemove = true },
        ) { Chevron() }
    }

    if (confirmRemove) {
        AlertDialog(
            onDismissRequest = { confirmRemove = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.remove_vault_q)) },
            text = { Text(stringResource(R.string.remove_vault_warning)) },
            confirmButton = {
                QuietButton(stringResource(R.string.remove), {
                    deleteVault()
                    Keys.clearAll()
                    confirmRemove = false
                    Session.refresh()
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { confirmRemove = false }, color = Palette.Dim) },
        )
    }
}

/** A category on the settings home: a coloured badge, its name, and where it stands now. */
@Composable
private fun CategoryRow(icon: ImageVector, color: Color, title: String, summary: String, onClick: () -> Unit) {
    SettingRow(title, summary, icon, color, solid = true, badge = 40.dp, onClick = onClick) { Chevron() }
}
