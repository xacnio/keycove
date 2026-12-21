package dev.xacnio.keycove.ui.item

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.ui.settings.AppIcon
import dev.xacnio.keycove.ui.settings.ListedApp
import dev.xacnio.keycove.ui.settings.Spinner
import dev.xacnio.keycove.ui.settings.launcherApps
import java.text.Collator
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.AppLinkInput
import uniffi.keycove_mobile.ItemInput
import uniffi.keycove_mobile.PlatformInfo

/**
 * The "add app" sheet: the phone's apps to pick from (those the manifest's launcher query shows,
 * no QUERY_ALL_PACKAGES), and the manual form ([AddAppForm]) for an app that isn't installed or
 * another platform. The apps already in [linked] are marked and can't be picked again.
 */
@Composable
internal fun AddAppSheet(linked: List<AppLinkInput>, platforms: List<PlatformInfo>, onAdd: (AppLinkInput) -> Unit) {
    var manual by rememberSaveable { mutableStateOf(false) }
    if (manual) {
        AddAppForm(platforms, onAdd)
    } else {
        // As a captured login keeps its app (the library's `capture`): platform, package, its name.
        InstalledAppPicker(linked, onPick = { app -> onAdd(AppLinkInput("android", app.packageName, "", app.label)) }, onManual = { manual = true })
    }
}

/**
 * The form with app link [link] added; a login without a title yet takes the app's name, as one
 * saved in that app does. The app's icon follows once saved (`LoginAppIcons`, after the list is
 * read again), for a login without an icon or a site.
 */
internal fun ItemInput.withApp(link: AppLinkInput): ItemInput =
    copy(apps = apps + link, title = if (title.isBlank() && link.name.isNotBlank()) link.name else title)

private val PickRowShape = RoundedCornerShape(14.dp)

/** The launcher's apps by name, searchable by name or package; manual entry at the bottom. */
@Composable
private fun InstalledAppPicker(linked: List<AppLinkInput>, onPick: (ListedApp) -> Unit, onManual: () -> Unit) {
    val context = LocalContext.current
    val apps by produceState<List<ListedApp>?>(null) {
        value = withContext(Dispatchers.IO) {
            val collator = Collator.getInstance()
            launcherApps(context).sortedWith { a, b -> collator.compare(a.label, b.label) }
        }
    }
    var query by rememberSaveable { mutableStateOf("") }
    val taken = remember(linked) {
        linked.filter { it.platform == "android" }.mapTo(HashSet()) { it.id.trim().lowercase(Locale.ROOT) }
    }
    Column(Modifier.fillMaxSize()) {
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                stringResource(R.string.itm_add_app),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
            )
            KcField(query, { query = it }, stringResource(R.string.apppick_search), imeAction = ImeAction.Done)
        }
        Box(Modifier.fillMaxWidth().weight(1f)) {
            val all = apps
            val words = query.trim()
            val rows = remember(all, words) {
                all?.filter { words.isEmpty() || it.label.contains(words, ignoreCase = true) || it.packageName.contains(words, ignoreCase = true) }
            }
            when {
                rows == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner() }
                rows.isEmpty() -> Text(
                    stringResource(R.string.no_results),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 20.dp),
                )
                else -> LazyColumn(
                    Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                ) {
                    items(rows, key = { it.key }) { app ->
                        InstalledAppRow(app, app.key in taken) { onPick(app) }
                    }
                }
            }
        }
        HorizontalDivider(color = Palette.Line, thickness = 1.dp)
        SmallAction(
            stringResource(R.string.apppick_manual),
            Icons.Outlined.Edit,
            onManual,
            Modifier.navigationBarsPadding().padding(horizontal = 10.dp, vertical = 6.dp),
        )
    }
}

/** One installed app: icon, name, package under it; one already linked is dimmed and checked. */
@Composable
private fun InstalledAppRow(app: ListedApp, linked: Boolean, onPick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 3.dp)
            .clip(PickRowShape)
            .glass(PickRowShape)
            .clickable(enabled = !linked, onClick = onPick)
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp)
            .alpha(if (linked) 0.55f else 1f),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        AppIcon(app.packageName, 36.dp)
        Column(Modifier.weight(1f)) {
            Text(app.label, style = MaterialTheme.typography.titleMedium, color = Palette.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                if (linked) stringResource(R.string.apppick_linked) + " · " + app.packageName else app.packageName,
                color = Palette.Mute,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (linked) Icon(Icons.Outlined.CheckCircle, null, tint = Palette.Success, modifier = Modifier.size(20.dp))
    }
}
