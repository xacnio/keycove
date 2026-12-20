package dev.xacnio.keycove.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.FileUpload
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Password
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.SwitchAccount
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.settings.AboutPage
import dev.xacnio.keycove.ui.settings.AppearancePage
import dev.xacnio.keycove.ui.settings.AutofillPage
import dev.xacnio.keycove.ui.settings.Chevron
import dev.xacnio.keycove.ui.settings.ExcludedAppsPage
import dev.xacnio.keycove.ui.settings.ExportPage
import dev.xacnio.keycove.ui.settings.GeneralPage
import dev.xacnio.keycove.ui.settings.Hue
import dev.xacnio.keycove.ui.settings.ImportPage
import dev.xacnio.keycove.ui.settings.ManagePage
import dev.xacnio.keycove.ui.settings.MasterPasswordPage
import dev.xacnio.keycove.ui.settings.OpenSourcePage
import dev.xacnio.keycove.ui.settings.ProfilesPage
import dev.xacnio.keycove.ui.settings.ProtectedPage
import dev.xacnio.keycove.ui.settings.RowDivider
import dev.xacnio.keycove.ui.settings.CaptureWarning
import dev.xacnio.keycove.ui.settings.SecurityPage
import dev.xacnio.keycove.ui.settings.SettingRow
import dev.xacnio.keycove.ui.settings.SettingsGroup
import dev.xacnio.keycove.ui.settings.SettingsPage
import dev.xacnio.keycove.ui.settings.SyncPage
import dev.xacnio.keycove.ui.settings.ToolsState
import dev.xacnio.keycove.ui.settings.autofillSummary
import dev.xacnio.keycove.ui.settings.languageName
import dev.xacnio.keycove.ui.settings.protectedSummary
import dev.xacnio.keycove.ui.settings.rememberToolsState
import dev.xacnio.keycove.ui.settings.securitySummary

/**
 * Settings: a home of categories in the desktop's order (`settings_page.rs`, `Section`), each
 * opening its own page: `general`, `profiles`, `security`, `master_password`, `protected`, `sync`,
 * `import`, `export`, `autofill` (the desktop's Browser), `appearance`, `about`. System back closes
 * a page before it leaves Settings. [onOpen] opens a tool by its route: `generator`, `audit`,
 * `emails`, `section`, `trash`.
 */
@Composable
fun SettingsScreen(onBack: () -> Unit, onOpen: (String) -> Unit = {}, start: String? = null, tabBar: Boolean = false) {
    var page by rememberSaveable { mutableStateOf(start) }
    val up: () -> Unit = {
        when (page) {
            // Opened straight on a page (the home screen's sync button): back goes where it came from.
            null, start -> onBack()
            "open_source" -> page = "about"
            "manage" -> page = "general"
            "excluded_apps" -> page = "autofill"
            else -> page = null
        }
    }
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

    // Opened from the floating bar, its first page keeps the bar.
    TabScreen(NavTab.Settings, onOpen, showBar = tabBar && page == null) {
        Backdrop {
            AnimatedContent(
                page,
                transitionSpec = {
                    if (pageDepth(targetState) > pageDepth(initialState)) {
                        (slideInHorizontally { it / 5 } + fadeIn()) togetherWith (slideOutHorizontally { -it / 5 } + fadeOut())
                    } else {
                        (slideInHorizontally { -it / 5 } + fadeIn()) togetherWith (slideOutHorizontally { it / 5 } + fadeOut())
                    }
                },
                label = "settings page",
            ) { shown ->
                pages.SaveableStateProvider(shown ?: "home") {
                    // Excluded apps scrolls its own (lazy) list of every app.
                    SettingsPage(pageTitle(shown), onBack = if (tabBar && shown == null) null else up, scroll = shown != "excluded_apps") {
                        when (shown) {
                            "general" -> GeneralPage(tools, onOpen, onManage = { page = "manage" })
                            "manage" -> ManagePage(toast)
                            "profiles" -> ProfilesPage(toast)
                            "security" -> SecurityPage()
                            "master_password" -> MasterPasswordPage()
                            "protected" -> ProtectedPage(tools, onOpen)
                            "sync" -> SyncPage(toast)
                            "import" -> ImportPage(toast)
                            "export" -> ExportPage(toast)
                            "autofill" -> AutofillPage(autofill, accessibility, onExcluded = { page = "excluded_apps" })
                            "excluded_apps" -> ExcludedAppsPage()
                            "appearance" -> AppearancePage(toast)
                            "about" -> AboutPage(onOpenSource = { page = "open_source" })
                            "open_source" -> OpenSourcePage()
                            else -> SettingsHome(autofill, accessibility, tools) { page = it }
                        }
                    }
                }
            }
        }
    }
}

/**
 * How deep a page sits: the home 0, its pages 1, Open-source licenses, Manage data and Excluded
 * apps under theirs 2.
 */
private fun pageDepth(page: String?): Int = when (page) {
    null -> 0
    "open_source", "manage", "excluded_apps" -> 2
    else -> 1
}

@Composable
private fun pageTitle(page: String?): String = stringResource(
    when (page) {
        "general" -> R.string.settings_general
        "manage" -> R.string.manage_title
        "profiles" -> R.string.profiles
        "security" -> R.string.section_security
        "master_password" -> R.string.master_password
        "protected" -> R.string.settings_protected
        "sync" -> R.string.settings_sync
        "import" -> R.string.import_title
        "export" -> R.string.export_title
        "autofill" -> R.string.settings_autofill
        "excluded_apps" -> R.string.excluded_apps
        "appearance" -> R.string.section_appearance
        "about" -> R.string.settings_about
        "open_source" -> R.string.about_licenses
        else -> R.string.settings
    },
)

/**
 * The categories, in the desktop's order; the dividers between the groups only ease reading.
 * Autofill stands where the desktop has Browser.
 */
@Composable
private fun SettingsHome(autofill: Boolean, accessibility: Boolean, tools: ToolsState, onPage: (String) -> Unit) {
    // Screenshot protection turned off: said here until it is back on.
    CaptureWarning { onPage("security") }
    SettingsGroup(null) {
        CategoryRow(Icons.Outlined.Settings, Hue.About, stringResource(R.string.settings_general), value = languageName()) {
            onPage("general")
        }
        RowDivider()
        // The separate vaults on this phone; the open one's name at the right while there are several.
        val profiles by dev.xacnio.keycove.Profiles.list.collectAsState()
        CategoryRow(
            Icons.Outlined.SwitchAccount,
            Hue.Language,
            stringResource(R.string.profiles),
            value = profiles.firstOrNull { it.active }?.name?.takeIf { profiles.size > 1 },
        ) { onPage("profiles") }
    }

    SettingsGroup(null) {
        CategoryRow(Icons.Outlined.Shield, Hue.Security, stringResource(R.string.section_security), securitySummary()) {
            onPage("security")
        }
        RowDivider()
        CategoryRow(Icons.Outlined.Key, Hue.Security, stringResource(R.string.master_password)) {
            onPage("master_password")
        }
        RowDivider()
        CategoryRow(
            if (tools.section == "open") Icons.Outlined.LockOpen else Icons.Outlined.Lock,
            Hue.Language,
            stringResource(R.string.settings_protected),
            protectedSummary(tools),
        ) { onPage("protected") }
    }

    SettingsGroup(null) {
        CategoryRow(Icons.Outlined.CloudSync, Hue.Sync, stringResource(R.string.settings_sync), syncSummary()) {
            onPage("sync")
        }
        RowDivider()
        CategoryRow(Icons.Outlined.FileDownload, Hue.Sync, stringResource(R.string.import_title), stringResource(R.string.settings_sum_transfer)) {
            onPage("import")
        }
        RowDivider()
        CategoryRow(Icons.Outlined.FileUpload, Hue.Sync, stringResource(R.string.export_title)) {
            onPage("export")
        }
    }

    SettingsGroup(null) {
        CategoryRow(Icons.Outlined.Password, Hue.Autofill, stringResource(R.string.settings_autofill), autofillSummary(autofill, accessibility)) {
            onPage("autofill")
        }
        RowDivider()
        CategoryRow(Icons.Outlined.Palette, Hue.Appearance, stringResource(R.string.section_appearance), lookSummary()) {
            onPage("appearance")
        }
        RowDivider()
        CategoryRow(
            Icons.Outlined.Info,
            Hue.About,
            stringResource(R.string.settings_about),
            value = BuildConfig.VERSION_NAME,
        ) { onPage("about") }
    }
}

/**
 * A category on the settings home: a coloured badge, its name, and where it stands now on one
 * line under it ([summary]) or as a short [value] at the right.
 */
@Composable
private fun CategoryRow(icon: ImageVector, color: Color, title: String, summary: String? = null, value: String? = null, onClick: () -> Unit) {
    SettingRow(title, summary, icon, color, solid = true, subtitleLines = 1, onClick = onClick) {
        if (value != null) {
            Text(
                value,
                color = Palette.Dim,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = 140.dp).padding(end = 2.dp),
            )
        }
        Chevron()
    }
}
