package dev.xacnio.keycove.ui.tools

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.GppGood
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.CardShape
import dev.xacnio.keycove.ui.FormScreen
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.ItemTile
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import uniffi.keycove_mobile.AuditIssue
import uniffi.keycove_mobile.AuditReport
import uniffi.keycove_mobile.BreachRange
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.breachPrefixes
import uniffi.keycove_mobile.securityAudit
import uniffi.keycove_mobile.vaultId
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.text.NumberFormat
import java.util.concurrent.atomic.AtomicInteger

private enum class Filter { All, Breached, Weak, Reused, Missing2fa, Old }

private fun Filter.keeps(issue: AuditIssue): Boolean = when (this) {
    Filter.All -> true
    Filter.Breached -> issue.breached != null
    Filter.Weak -> issue.weak != null
    Filter.Reused -> issue.reusedWith > 0u
    Filter.Missing2fa -> issue.missing2fa
    Filter.Old -> issue.oldDays != null
}

/**
 * The answers of the last breach check, kept while the app runs so a rescan (after fixing an
 * item) does not lose them. They are the public range lists, not passwords.
 */
private object BreachMemory {
    var vault: String? = null
    var ranges: List<BreachRange>? = null

    fun current(): List<BreachRange>? = ranges?.takeIf { vault != null && vault == vaultId() }

    fun keep(ranges: List<BreachRange>) {
        vault = vaultId()
        this.ranges = ranges
    }

    fun forget() {
        vault = null
        ranges = null
    }
}

private val PREFIX = Regex("^[0-9A-Fa-f]{5}$")

/** One range from Have I Been Pwned, padded so its size says nothing about the prefix. */
private fun fetchRange(prefix: String): String {
    require(PREFIX.matches(prefix)) { "bad prefix" }
    val connection = URL("https://api.pwnedpasswords.com/range/$prefix").openConnection() as HttpURLConnection
    return try {
        connection.connectTimeout = 15_000
        connection.readTimeout = 15_000
        connection.useCaches = false
        connection.setRequestProperty("Add-Padding", "true")
        connection.setRequestProperty("User-Agent", "Keycove-Android")
        val code = connection.responseCode
        if (code != HttpURLConnection.HTTP_OK) throw IOException("HTTP $code")
        connection.inputStream.bufferedReader().use { it.readText() }
    } finally {
        connection.disconnect()
    }
}

/** Every prefix, a few at a time; [onDone] counts finished ones (from any thread). */
private suspend fun fetchRanges(prefixes: List<String>, onDone: (Int) -> Unit): List<BreachRange> = coroutineScope {
    val gate = Semaphore(6)
    val done = AtomicInteger()
    prefixes.map { prefix ->
        async(Dispatchers.IO) {
            gate.withPermit {
                BreachRange(prefix, fetchRange(prefix)).also { onDone(done.incrementAndGet()) }
            }
        }
    }.awaitAll()
}

private fun scoreColor(level: String): Color = when (level) {
    "excellent", "good" -> Palette.Success
    "needs_improvement" -> Palette.Warn
    else -> Palette.Danger
}

/** The security check: weak, reused, old, breached passwords; logins without 2FA. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AuditScreen(onBack: () -> Unit, onOpen: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val items by Session.itemList.collectAsState()
    var report by remember { mutableStateOf<AuditReport?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var scanning by remember { mutableStateOf(false) }
    var checking by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf(false) }
    var progress by remember { mutableIntStateOf(0) }
    var total by remember { mutableIntStateOf(0) }
    var filterName by rememberSaveable { mutableStateOf(Filter.All.name) }
    val filter = Filter.valueOf(filterName)

    val scanFailed = stringResource(R.string.tools_audit_scan_failed)
    val breachFailed = stringResource(R.string.tools_audit_breach_failed)
    val noneBreached = stringResource(R.string.tools_audit_none_breached)

    suspend fun scan() {
        scanning = true
        try {
            report = Session.work { securityAudit(BreachMemory.current()) }
            error = null
        } catch (failed: KeycoveException) {
            error = scanFailed.format(failed.message.orEmpty())
        } finally {
            scanning = false
        }
    }

    fun checkBreaches() {
        if (checking) return
        checking = true
        error = null
        progress = 0
        total = 0
        scope.launch {
            try {
                val prefixes = Session.work { breachPrefixes() }
                total = prefixes.size
                val ranges = fetchRanges(prefixes) { done -> progress = done }
                BreachMemory.keep(ranges)
                scan()
                val found = report?.breached ?: 0u
                if (found == 0u) toast(noneBreached) else filterName = Filter.Breached.name
            } catch (failed: KeycoveException) {
                error = breachFailed.format(failed.message.orEmpty())
            } catch (failed: kotlinx.coroutines.CancellationException) {
                throw failed
            } catch (failed: Exception) {
                // No network, a refused request, or no permission to go online.
                error = breachFailed.format(failed.message ?: failed.javaClass.simpleName)
            } finally {
                checking = false
            }
        }
    }

    // Again whenever the list changes: an item fixed from here comes back corrected.
    LaunchedEffect(items) { scan() }

    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            containerColor = Palette.Surface,
            icon = { Icon(Icons.Outlined.Public, null, tint = Palette.AccentText) },
            title = { Text(stringResource(R.string.tools_audit_breach_title)) },
            text = { Text(stringResource(R.string.tools_audit_breach_explain), color = Palette.Dim) },
            confirmButton = {
                TextButton(onClick = {
                    asking = false
                    checkBreaches()
                }) { Text(stringResource(R.string.tools_audit_breach_go), color = Palette.AccentText) }
            },
            dismissButton = {
                TextButton(onClick = { asking = false }) { Text(stringResource(R.string.cancel), color = Palette.Dim) }
            },
        )
    }

    FormScreen(stringResource(R.string.tools_audit_title), onBack) {
        Text(stringResource(R.string.tools_audit_local), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        val shown = report
        if (shown != null) ScoreCard(shown)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            SecondaryButton(
                if (checking) {
                    if (total > 0) stringResource(R.string.tools_audit_checking_count, progress, total) else stringResource(R.string.tools_audit_checking)
                } else {
                    stringResource(R.string.tools_audit_breach_button)
                },
                onClick = { asking = true },
                modifier = Modifier.weight(1f),
                icon = Icons.Outlined.Public,
                enabled = !checking && !scanning,
            )
            SecondaryButton(
                stringResource(R.string.tools_audit_rescan),
                onClick = { scope.launch { scan() } },
                icon = Icons.Outlined.Refresh,
                enabled = !checking && !scanning,
            )
        }
        Text(
            stringResource(if (shown?.breachChecked == true) R.string.tools_audit_breach_done else R.string.tools_audit_breach_note),
            color = Palette.Mute,
            style = MaterialTheme.typography.bodySmall,
        )
        error?.let { Note(it, Palette.Danger) }

        if (shown == null) {
            if (scanning) {
                Box(Modifier.fillMaxWidth().padding(top = 40.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = Palette.Accent)
                }
            }
        } else {
            Results(shown, filter, { next -> filterName = (if (filter == next) Filter.All else next).name }, onOpen)
        }
    }
}

@Composable
private fun Results(shown: AuditReport, filter: Filter, onPick: (Filter) -> Unit, onOpen: (String) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Tiles(shown, filter, onPick)

        val rows = shown.items.filter(filter::keeps)
        Panel {
            if (rows.isEmpty()) {
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 32.dp, horizontal = 16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(Icons.Outlined.GppGood, null, tint = Palette.Success, modifier = Modifier.size(30.dp))
                    Text(
                        stringResource(if (shown.checked == 0u) R.string.tools_audit_nothing_title else R.string.tools_audit_clean_title),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        stringResource(if (shown.checked == 0u) R.string.tools_audit_nothing_text else R.string.tools_audit_clean_text),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            } else {
                rows.forEachIndexed { index, issue ->
                    if (index > 0) Rule()
                    IssueRow(issue) { onOpen(issue.item.id) }
                }
            }
        }
    }
}

@Composable
private fun ScoreCard(report: AuditReport) {
    val color = scoreColor(report.scoreLevel)
    val troubled = report.items.size
    Panel {
        Row(Modifier.padding(18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(18.dp)) {
            Box(Modifier.size(84.dp), contentAlignment = Alignment.Center) {
                Canvas(Modifier.size(84.dp)) {
                    val stroke = 6.dp.toPx()
                    val inset = stroke / 2
                    val arc = Size(size.width - stroke, size.height - stroke)
                    drawArc(Palette.Line, 0f, 360f, false, Offset(inset, inset), arc, style = Stroke(stroke))
                    drawArc(color, -90f, 360f * report.score.toInt() / 100f, false, Offset(inset, inset), arc, style = Stroke(stroke, cap = StrokeCap.Round))
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(report.score.toString(), fontFamily = GeistMono, fontWeight = FontWeight.Bold, fontSize = 26.sp)
                    Text("/ 100", color = Palette.Mute, fontSize = 10.sp)
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(report.scoreLabel, color = color, style = MaterialTheme.typography.titleLarge)
                Text(
                    pluralStringResource(R.plurals.tools_audit_scanned, report.checked.toInt(), report.checked.toInt()) + " · " +
                        pluralStringResource(R.plurals.tools_audit_attention, troubled, troubled),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
    }
}

private class TileSpec(val filter: Filter, val icon: ImageVector, val color: Color, val count: Int, val label: Int, val hint: Int)

/** The issue kinds as tiles, two to a row; a tap filters the list to one kind. */
@Composable
private fun Tiles(report: AuditReport, selected: Filter, onPick: (Filter) -> Unit) {
    val tiles = buildList {
        if (report.breachChecked) {
            add(TileSpec(Filter.Breached, Icons.Outlined.Public, Palette.Danger, report.breached.toInt(), R.string.tools_audit_breached, R.string.tools_audit_breached_hint))
        }
        add(TileSpec(Filter.Weak, Icons.Outlined.Shield, Palette.Danger, report.weak.toInt(), R.string.tools_audit_weak, R.string.tools_audit_weak_hint))
        add(TileSpec(Filter.Reused, Icons.Outlined.ContentCopy, Palette.Warn, report.reused.toInt(), R.string.tools_audit_reused, R.string.tools_audit_reused_hint))
        add(TileSpec(Filter.Missing2fa, Icons.Outlined.Timer, Palette.AccentText, report.missing2fa.toInt(), R.string.tools_audit_2fa, R.string.tools_audit_2fa_hint))
        add(TileSpec(Filter.Old, Icons.Outlined.History, Palette.Dim, report.old.toInt(), R.string.tools_audit_old, R.string.tools_audit_old_hint))
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (pair in tiles.chunked(2)) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                for (tile in pair) Tile(tile, selected == tile.filter, Modifier.weight(1f)) { onPick(tile.filter) }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Tile(tile: TileSpec, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val active = if (tile.count == 0) Palette.Mute else tile.color
    Column(
        modifier
            .clip(CardShape)
            .background(if (on) Palette.Field else Palette.Surface.copy(alpha = 0.85f))
            .border(if (on) 1.5.dp else 1.dp, if (on) tile.color.copy(alpha = 0.7f) else Palette.Line, CardShape)
            .clickable(onClick = onClick)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(tile.icon, null, tint = active, modifier = Modifier.size(16.dp))
            Text(stringResource(tile.label), style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(
            tile.count.toString(),
            fontFamily = GeistMono,
            fontWeight = FontWeight.SemiBold,
            fontSize = 24.sp,
            color = if (tile.count == 0) Palette.Mute else Palette.Text,
        )
        Text(stringResource(tile.hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun IssueRow(issue: AuditIssue, onClick: () -> Unit) {
    val item = issue.item
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ItemTile(item.title, item.kind, size = 38.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Column {
                Text(
                    item.title.ifBlank { stringResource(R.string.untitled) },
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (item.subtitle.isNotBlank()) {
                    Text(item.subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                issue.breached?.let { count ->
                    IssueChip(stringResource(R.string.tools_audit_chip_breached, NumberFormat.getIntegerInstance().format(count.toLong())), Palette.Danger)
                }
                issue.weak?.let { level ->
                    IssueChip(stringResource(if (level.toInt() == 0) R.string.strength_very_weak else R.string.strength_weak), Palette.Danger)
                }
                if (issue.reusedWith > 0u) {
                    val count = issue.reusedWith.toInt()
                    IssueChip(pluralStringResource(R.plurals.tools_audit_chip_reused, count, count), Palette.Warn)
                }
                if (issue.missing2fa) IssueChip(stringResource(R.string.tools_audit_chip_2fa), Palette.AccentText)
                issue.oldDays?.let { days ->
                    val years = (days / 365).toInt().coerceAtLeast(1)
                    IssueChip(pluralStringResource(R.plurals.tools_audit_chip_years, years, years), Palette.Dim)
                }
            }
        }
        Icon(Icons.Outlined.ChevronRight, stringResource(R.string.tools_audit_fix), tint = Palette.AccentText)
    }
}

@Composable
private fun IssueChip(text: String, color: Color) {
    val shape = RoundedCornerShape(6.dp)
    Box(
        Modifier
            .clip(shape)
            .background(color.copy(alpha = 0.1f))
            .border(1.dp, color.copy(alpha = 0.3f), shape)
            .padding(horizontal = 7.dp, vertical = 3.dp),
    ) {
        Text(text, color = color, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
    }
}
