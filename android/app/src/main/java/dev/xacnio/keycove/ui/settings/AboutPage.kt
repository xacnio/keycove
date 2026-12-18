package dev.xacnio.keycove.ui.settings

import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Build
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Logo
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.TextLift
import dev.xacnio.keycove.ui.CardShape
import dev.xacnio.keycove.ui.glass

/** Who makes Keycove and where to find it. The same on iOS (`AppInfo` in `AboutSettings.swift`). */
object AppInfo {
    const val DEVELOPER = "Alperen Çetin"
    const val HANDLE = "xacnio"
    const val SOURCE = "https://github.com/xacnio/keycove"
    const val WEBSITE = "https://xacnio.github.io/keycove"
    const val EMAIL = "keycove@xacnio.dev"
    const val COPYRIGHT = "© 2026 Alperen Çetin"
}

/** Settings › About Keycove: the app, its developer, links, and the facts a bug report needs. */
@Composable
internal fun ColumnScope.AboutPage(onOpenSource: () -> Unit) {
    val context = LocalContext.current
    val open: (Intent) -> Unit = { intent -> runCatching { context.startActivity(intent) } }
    val view: (String) -> Unit = { url -> open(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }

    Column(
        Modifier.fillMaxWidth().glass(CardShape).padding(vertical = 24.dp, horizontal = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Logo(72)
        Text("Keycove", style = MaterialTheme.typography.titleLarge, color = Palette.Text)
        Text(stringResource(R.string.settings_version, BuildConfig.VERSION_NAME), style = MaterialTheme.typography.bodySmall, color = Palette.Dim)
        Text(
            stringResource(R.string.about_tagline),
            style = MaterialTheme.typography.bodyMedium,
            color = Palette.Dim,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 4.dp),
        )
    }

    SettingsGroup(stringResource(R.string.about_developer)) {
        SettingRow(AppInfo.DEVELOPER, "@" + AppInfo.HANDLE, Icons.Outlined.Person)
    }

    SettingsGroup(stringResource(R.string.about_links)) {
        LinkRow(stringResource(R.string.about_source), "github.com/xacnio/keycove", Icons.Outlined.Code) { view(AppInfo.SOURCE) }
        RowDivider()
        LinkRow(stringResource(R.string.about_website), "xacnio.github.io/keycove", Icons.Outlined.Language) { view(AppInfo.WEBSITE) }
        RowDivider()
        LinkRow(stringResource(R.string.about_contact), AppInfo.EMAIL, Icons.Outlined.Email) {
            open(Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:${AppInfo.EMAIL}")))
        }
        RowDivider()
        SettingRow(stringResource(R.string.about_licenses), icon = Icons.Outlined.Description, onClick = onOpenSource) { Chevron() }
    }

    SettingsGroup(stringResource(R.string.about_app_info), note = stringResource(R.string.about_privacy)) {
        FactRow(stringResource(R.string.about_version), BuildConfig.VERSION_NAME, Icons.Outlined.Info)
        RowDivider()
        FactRow(stringResource(R.string.about_build), BuildConfig.VERSION_CODE.toString(), Icons.Outlined.Build)
        RowDivider()
        FactRow(stringResource(R.string.about_system), "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})", Icons.Outlined.PhoneAndroid)
    }

    Text(
        AppInfo.COPYRIGHT,
        style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
        color = Palette.Dim,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
    )
}

@Composable
private fun LinkRow(title: String, shown: String?, icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit) {
    SettingRow(title, shown, icon, onClick = onClick) {
        Icon(Icons.AutoMirrored.Outlined.OpenInNew, null, tint = Palette.Mute, modifier = Modifier.padding(start = 4.dp))
    }
}

@Composable
private fun FactRow(title: String, value: String, icon: androidx.compose.ui.graphics.vector.ImageVector) {
    SettingRow(title, icon = icon) {
        Text(value, style = MaterialTheme.typography.bodySmall, color = Palette.Mute, fontFamily = FontFamily.Monospace)
    }
}

/** One open-source project inside the app, from `assets/open_source.json` (shared with the iPhone app). */
internal data class OpenSourceProject(val group: String, val name: String, val detail: String, val url: String, val license: String)

private fun loadOpenSource(context: android.content.Context): List<OpenSourceProject> = runCatching {
    val list = org.json.JSONObject(context.assets.open("open_source.json").bufferedReader().use { it.readText() }).getJSONArray("projects")
    (0 until list.length()).map { i ->
        val o = list.getJSONObject(i)
        OpenSourceProject(o.getString("group"), o.getString("name"), o.optString("detail"), o.getString("url"), o.getString("license"))
    }
}.getOrDefault(emptyList())

/** Settings › About › Open-source licenses: every project Keycove is built on, its license, and a link to it. */
@Composable
internal fun ColumnScope.OpenSourcePage() {
    val context = LocalContext.current
    val projects by produceState(emptyList<OpenSourceProject>()) {
        value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { loadOpenSource(context) }
    }
    PageIntro(stringResource(R.string.oss_intro))
    listOf(
        "vault" to R.string.oss_group_vault,
        "android" to R.string.oss_group_android,
        "assets" to R.string.oss_group_assets,
    ).forEach { (group, label) ->
        val shown = projects.filter { it.group == group }
        if (shown.isEmpty()) return@forEach
        SettingsGroup(stringResource(label)) {
            shown.forEachIndexed { i, project ->
                if (i > 0) RowDivider(inset = 16.dp)
                OpenSourceRow(project) {
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(project.url))) }
                }
            }
        }
    }
}

@Composable
private fun OpenSourceRow(project: OpenSourceProject, onClick: () -> Unit) {
    SettingRow(project.name, project.detail.ifBlank { null }, onClick = onClick, detail = project.license, detailColor = Palette.Dim) {
        Icon(Icons.AutoMirrored.Outlined.OpenInNew, null, tint = Palette.Mute, modifier = Modifier.padding(start = 4.dp))
    }
}
