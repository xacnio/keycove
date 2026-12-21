package dev.xacnio.keycove.ui.settings

import android.content.Context
import android.content.Intent
import android.util.LruCache
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Android
import androidx.compose.material.icons.outlined.ChevronRight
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
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.graphics.drawable.toBitmap
import dev.xacnio.keycove.R
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.LocalBarRoom
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.glass
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.ExcludedAppInfo
import java.text.Collator
import java.util.Locale

/**
 * Settings › Autofill › Excluded apps: every app on the launcher Keycove can see (the manifest's
 * launcher query), and any the vault lists that isn't there, each with what Keycove stays out of
 * in it (synced with the vault). A tap opens a row to its three switches (saving, the floating
 * button, suggestions), all off at first; all three off again takes the app off the vault's list,
 * its row stays. Apps with something off come first, the rest by name; the order is set when the
 * page opens and when the search changes, never under a switch.
 */
@Composable
internal fun ColumnScope.ExcludedAppsPage() {
    val context = LocalContext.current
    val launcher by produceState<List<ListedApp>?>(null) {
        ExcludedApps.refresh()
        value = withContext(Dispatchers.IO) { launcherApps(context) }
    }
    var query by rememberSaveable { mutableStateOf("") }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    val listed = ExcludedApps.apps
    val byKey = remember(listed) { listed.associateBy { it.`package` } }

    PageIntro(stringResource(R.string.excluded_page_intro))
    KcField(query, { query = it }, stringResource(R.string.excluded_search), imeAction = ImeAction.Done)
    val apps = launcher
    if (apps == null) {
        Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { Spinner() }
        return
    }
    // The vault's list as it is now, read without keying on it: a switch doesn't move its row.
    val rows = remember(apps, query) { arrange(apps, ExcludedApps.apps, query) }
    if (rows.isEmpty()) {
        Note(stringResource(R.string.no_results))
        return
    }
    LazyColumn(
        Modifier.fillMaxWidth().weight(1f),
        contentPadding = PaddingValues(bottom = 24.dp + LocalBarRoom.current),
    ) {
        items(rows, key = { it.key }) { app ->
            AppRow(
                app,
                byKey[app.key],
                expanded = open == app.key,
                onToggle = { open = if (open == app.key) null else app.key },
            )
        }
    }
}

private val RowShape = RoundedCornerShape(14.dp)

/** One app: closed, its icon, name and what is off; open, the three switches. */
@Composable
private fun AppRow(app: ListedApp, info: ExcludedAppInfo?, expanded: Boolean, onToggle: () -> Unit) {
    val save = info?.save == true
    val bubble = info?.bubble == true
    val fill = info?.fill == true
    val parts = listOfNotNull(
        stringResource(R.string.excluded_part_save).takeIf { save },
        stringResource(R.string.floating_button).takeIf { bubble },
        stringResource(R.string.excluded_part_fill).takeIf { fill },
    )
    val summary = when (parts.size) {
        0 -> stringResource(R.string.excluded_nothing)
        3 -> stringResource(R.string.excluded_everything)
        else -> parts.joinToString(", ")
    }
    val change: (Boolean, Boolean, Boolean) -> Unit = { s, b, f -> ExcludedApps.set(app.packageName, s, b, f) }
    val turn by animateFloatAsState(if (expanded) 90f else 0f, label = "chevron")
    Column(Modifier.fillMaxWidth().padding(vertical = 3.dp).glass(RowShape)) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .clickable(onClick = onToggle)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            AppIcon(app.packageName.takeIf { app.installed }, 28.dp)
            Column(Modifier.weight(1f)) {
                Text(app.label, style = MaterialTheme.typography.titleMedium, color = Palette.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    summary,
                    color = if (parts.isEmpty()) Palette.Mute else Palette.Warn,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.rotate(turn))
        }
        AnimatedVisibility(expanded, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
            Column(Modifier.fillMaxWidth().padding(start = 42.dp, bottom = 4.dp)) {
                SwitchSettingRow(stringResource(R.string.excluded_no_save), save, null, Hue.Autofill, stringResource(R.string.excluded_no_save_text)) {
                    change(it, bubble, fill)
                }
                SwitchSettingRow(stringResource(R.string.excluded_no_bubble), bubble, null, Hue.Autofill) {
                    change(save, it, fill)
                }
                SwitchSettingRow(stringResource(R.string.excluded_no_fill), fill, null, Hue.Autofill) {
                    change(save, bubble, it)
                }
            }
        }
    }
}

/**
 * An app on the page: its package as installed (or as the vault keeps it, lowercase, when it isn't
 * [installed] or visible), its name (the package then), and [key], the vault's spelling.
 */
internal class ListedApp(val packageName: String, val label: String, val installed: Boolean) {
    val key: String = packageName.lowercase(Locale.ROOT)
}

/** The launcher’s apps Keycove may see, once each, without Keycove (also the editor’s app picker). */
internal fun launcherApps(context: Context): List<ListedApp> {
    val manager = context.packageManager
    val found = runCatching {
        manager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
    }.getOrDefault(emptyList())
    return found
        .distinctBy { it.activityInfo.packageName.lowercase(Locale.ROOT) }
        .filter { it.activityInfo.packageName != context.packageName }
        .map {
            val name = it.activityInfo.packageName
            ListedApp(name, runCatching { it.loadLabel(manager).toString() }.getOrDefault(name).ifBlank { name }, installed = true)
        }
}

/**
 * The rows for [query] (by name or package): the launcher's apps and those [listed] but not on
 * it, the ones with something off first, each part by name.
 */
private fun arrange(launcher: List<ListedApp>, listed: List<ExcludedAppInfo>, query: String): List<ListedApp> {
    val seen = launcher.mapTo(HashSet()) { it.key }
    val all = launcher + listed.filter { it.`package` !in seen }.map { ListedApp(it.`package`, it.`package`, installed = false) }
    val off = listed.filter { it.save || it.bubble || it.fill }.mapTo(HashSet()) { it.`package` }
    val words = query.trim()
    val collator = Collator.getInstance()
    return all
        .filter { words.isEmpty() || it.label.contains(words, ignoreCase = true) || it.packageName.contains(words, ignoreCase = true) }
        .sortedWith(compareBy<ListedApp> { it.key !in off }.thenComparator { a, b -> collator.compare(a.label, b.label) })
}

/** App icons drawn once, by package and size, up to a few MB; null: none to show (the generic one then). */
private object AppIconCache {
    private class Drawn(val image: ImageBitmap?)

    private val drawn = object : LruCache<String, Drawn>(8 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Drawn): Int = value.image?.let { it.width * it.height * 4 } ?: 64
    }

    fun peek(key: String): ImageBitmap? = drawn.get(key)?.image

    fun load(context: Context, packageName: String, px: Int): ImageBitmap? {
        val key = "$packageName@$px"
        drawn.get(key)?.let { return it.image }
        val icon = runCatching {
            context.packageManager.getApplicationIcon(packageName).toBitmap(px, px).asImageBitmap()
        }.getOrNull()
        drawn.put(key, Drawn(icon))
        return icon
    }
}

/** Icons load a few at a time, off the main thread. */
@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
private val iconLoading = Dispatchers.IO.limitedParallelism(3)

/** The app's icon at [size]; the generic Android one while it loads, or for no [packageName] or icon. */
@Composable
internal fun AppIcon(packageName: String?, size: Dp) {
    val context = LocalContext.current
    val px = with(LocalDensity.current) { size.roundToPx() }
    val icon by produceState(packageName?.let { AppIconCache.peek("$it@$px") }, packageName, px) {
        if (packageName == null) {
            value = null
            return@produceState
        }
        value = AppIconCache.peek("$packageName@$px") ?: withContext(iconLoading) { AppIconCache.load(context, packageName, px) }
    }
    val shown = icon
    if (shown != null) {
        Image(shown, null, Modifier.size(size))
    } else {
        Icon(Icons.Outlined.Android, null, tint = Palette.Dim, modifier = Modifier.size(size))
    }
}
