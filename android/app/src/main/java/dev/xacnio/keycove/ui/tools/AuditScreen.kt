package dev.xacnio.keycove.ui.tools

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.items
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextAlign
import dev.xacnio.keycove.ui.LazyFormScreen
import dev.xacnio.keycove.ui.TextLift
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.GppGood
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Timer
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import dev.xacnio.keycove.ui.glass
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.CardShape
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.ItemTile
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.AuditIssue
import uniffi.keycove_mobile.AuditReport
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.RenewalItem
import uniffi.keycove_mobile.markRenewed
import uniffi.keycove_mobile.renewals
import uniffi.keycove_mobile.BreachProgress
import uniffi.keycove_mobile.checkBreaches as checkBreachesOnline
import uniffi.keycove_mobile.securityAudit
import uniffi.keycove_mobile.setAuditIgnored
import uniffi.keycove_mobile.auditBreaches
import uniffi.keycove_mobile.auditIssueMatches
import java.text.NumberFormat
import kotlinx.coroutines.withContext

private enum class Filter { All, Breached, Weak, Reused, Missing2fa, Old, Renewal }

/** The filter's key in the library (`auditFilters()`): `all`, `breached`, `weak`, `reused`, `missing_2fa`, `old`, `renewal`. */
private val Filter.key: String
    get() = when (this) {
        Filter.All -> "all"
        Filter.Breached -> "breached"
        Filter.Weak -> "weak"
        Filter.Reused -> "reused"
        Filter.Missing2fa -> "missing_2fa"
        Filter.Old -> "old"
        Filter.Renewal -> "renewal"
    }

/** Whether the filter lists this issue row, by the library's rule (the reminders have their own section, not issue rows). */
private fun Filter.keeps(issue: AuditIssue): Boolean = auditIssueMatches(key, issue)

/** A finding's first-seen stamp (Unix ms) as a date the person reads. */
private fun foundDate(millis: Long): String =
    java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM).format(java.util.Date(millis))

private fun scoreColor(level: String): Color = when (level) {
    "excellent", "good" -> Palette.Success
    "needs_improvement" -> Palette.Warn
    else -> Palette.Danger
}

/**
 * The security check: weak, reused, old, breached passwords; logins without 2FA. [startOnRenewals] opens
 * it on the reminders due (a renewal notification's tap).
 */
@Composable
fun AuditScreen(onBack: () -> Unit, onOpen: (String) -> Unit, startOnRenewals: Boolean = false) {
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
    var filterName by rememberSaveable { mutableStateOf((if (startOnRenewals) Filter.Renewal else Filter.All).name) }
    val filter = Filter.valueOf(filterName)
    // The reminders due now or within a week, soonest first (read off the main thread: it opens secrets).
    var renewalsDue by remember { mutableStateOf<List<RenewalItem>>(emptyList()) }
    var renewalVersion by remember { mutableIntStateOf(0) }
    LaunchedEffect(items, renewalVersion) {
        renewalsDue = Session.work {
            try {
                renewals().filter { it.renewal.state != "later" }.sortedBy { it.renewal.daysLeft }
            } catch (_: KeycoveException) {
                emptyList()
            }
        }
    }
    val markedText = stringResource(R.string.renewal_marked)
    fun markDone(id: String) {
        try {
            markRenewed(id)
            Session.reload()
            renewalVersion++
            toast(markedText)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }

    val scanFailed = stringResource(R.string.tools_audit_scan_failed)
    val breachFailed = stringResource(R.string.tools_audit_breach_failed)
    val noneBreached = stringResource(R.string.tools_audit_none_breached)

    suspend fun scan() {
        scanning = true
        try {
            // The last breach check's ranges, which the library keeps for this vault while the
            // app runs, so a rescan (after fixing an item) does not lose them.
            report = Session.work { securityAudit(auditBreaches()) }
            error = null
        } catch (failed: KeycoveException) {
            error = scanFailed.format(failed.message.orEmpty())
        } finally {
            scanning = false
        }
    }

    val ignoredText = stringResource(R.string.tools_audit_ignored_toast)
    val unignoredText = stringResource(R.string.tools_audit_unignored_toast)
    /** Sets a login aside in the audit (or brings its warnings back), then scans again. */
    fun setIgnored(id: String, ignored: Boolean) {
        scope.launch {
            try {
                Session.work { setAuditIgnored(id, ignored) }
                toast(if (ignored) ignoredText else unignoredText)
                Session.reload()
                scan()
            } catch (failed: KeycoveException) {
                toast(failed.message.orEmpty())
            }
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
                // The library asks Have I Been Pwned (a few ranges at a time); it reports from
                // its own threads. Not on the vault's thread: the vault is free meanwhile.
                fun counted(done: Int, all: Int) {
                    progress = done
                    total = all
                }
                val counter = object : BreachProgress {
                    override fun progress(finished: UInt, total: UInt) = counted(finished.toInt(), total.toInt())
                }
                withContext(Dispatchers.IO) { checkBreachesOnline(counter) }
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

    val shown = report
    val rows = remember(shown, filter) { shown?.items?.filter(filter::keeps).orEmpty() }
    LazyFormScreen(stringResource(R.string.tools_audit_title), onBack, spacing = 8.dp) {
        item(key = "score") {
            if (shown != null) {
                ScoreCard(shown)
            } else {
                Panel {
                    Box(Modifier.fillMaxWidth().height(120.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = Palette.Accent)
                    }
                }
            }
        }
        item(key = "actions") {
            Column(Modifier.padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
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
                    stringResource(if (shown?.breachChecked == true) R.string.tools_audit_breach_done else R.string.tools_audit_breach_note) +
                        " " + stringResource(R.string.tools_audit_local),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
                error?.let { Note(it, Palette.Danger) }
            }
        }
        if (shown != null) {
            item(key = "tiles") {
                Box(Modifier.padding(vertical = 6.dp)) {
                    Tiles(shown, renewalsDue.size, filter) { next -> filterName = (if (filter == next) Filter.All else next).name }
                }
            }
            if (filter != Filter.Renewal) {
                if (rows.isEmpty()) {
                    item(key = "clean") { Clean(shown) }
                } else {
                    items(rows, key = { it.item.id }, contentType = { "issue" }) { issue ->
                        IssueRow(issue, onIgnore = { setIgnored(issue.item.id, true) }) { onOpen(issue.item.id) }
                    }
                }
            }
            // The logins set aside: left out of the findings and the score, until brought back.
            if (filter == Filter.All && shown.ignored.isNotEmpty()) {
                item(key = "ignored") {
                    Column(Modifier.padding(start = 4.dp, end = 4.dp, top = 14.dp, bottom = 2.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(stringResource(R.string.tools_audit_ignored_section), style = MaterialTheme.typography.titleSmall.copy(shadow = TextLift))
                        Text(stringResource(R.string.tools_audit_ignored_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
                    }
                }
                items(shown.ignored, key = { "ignored:" + it.id }, contentType = { "ignored" }) { item ->
                    IgnoredRow(item, onUnignore = { setIgnored(item.id, false) }) { onOpen(item.id) }
                }
            }
            if (filter == Filter.All || filter == Filter.Renewal) {
                item(key = "renewal") {
                    Column(Modifier.padding(start = 4.dp, end = 4.dp, top = 14.dp, bottom = 2.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(stringResource(R.string.renewal_section), style = MaterialTheme.typography.titleSmall.copy(shadow = TextLift))
                        Text(stringResource(R.string.renewal_section_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
                    }
                }
                if (renewalsDue.isEmpty()) {
                    item(key = "renewal-none") {
                        Panel {
                            Row(
                                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 18.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(Icons.Outlined.Alarm, null, tint = Palette.Success, modifier = Modifier.size(20.dp))
                                Text(stringResource(R.string.renewal_none), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
                            }
                        }
                    }
                } else {
                    items(renewalsDue, key = { "renew:" + it.item.id }, contentType = { "renewal" }) { due ->
                        RenewalRow(due, onMark = { markDone(due.item.id) }) { onOpen(due.item.id) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Clean(shown: AuditReport) {
    Panel {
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
                color = Palette.Dim,
                style = MaterialTheme.typography.bodySmall,
                textAlign = TextAlign.Center,
            )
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
                    drawArc(Palette.ink(0.14f), 0f, 360f, false, Offset(inset, inset), arc, style = Stroke(stroke))
                    drawArc(color, -90f, 360f * report.score.toInt() / 100f, false, Offset(inset, inset), arc, style = Stroke(stroke, cap = StrokeCap.Round))
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(report.score.toString(), fontFamily = GeistMono, fontWeight = FontWeight.Bold, fontSize = 26.sp)
                    Text("/ 100", color = Palette.Dim, fontSize = 10.sp)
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

private class TileSpec(val filter: Filter, val icon: ImageVector, val count: Int, val label: Int)

/** The issue kinds as compact tiles, two to a row; a tap filters the list to one kind. */
@Composable
private fun Tiles(report: AuditReport, renewalsDue: Int, selected: Filter, onPick: (Filter) -> Unit) {
    val tiles = buildList {
        if (report.breachChecked) add(TileSpec(Filter.Breached, Icons.Outlined.Public, report.breached.toInt(), R.string.tools_audit_breached))
        add(TileSpec(Filter.Weak, Icons.Outlined.Shield, report.weak.toInt(), R.string.tools_audit_weak))
        add(TileSpec(Filter.Reused, Icons.Outlined.ContentCopy, report.reused.toInt(), R.string.tools_audit_reused))
        add(TileSpec(Filter.Missing2fa, Icons.Outlined.Timer, report.missing2fa.toInt(), R.string.tools_audit_2fa))
        add(TileSpec(Filter.Old, Icons.Outlined.History, report.old.toInt(), R.string.tools_audit_old))
        add(TileSpec(Filter.Renewal, Icons.Outlined.Alarm, renewalsDue, R.string.renewal_section))
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (pair in tiles.chunked(2)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (tile in pair) Tile(tile, selected == tile.filter, Modifier.weight(1f)) { onPick(tile.filter) }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
}

@Composable
private fun Tile(tile: TileSpec, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier
            .heightIn(min = 56.dp)
            .glass(shape, tint = if (on) Palette.Accent else null)
            .then(if (on) Modifier.border(1.dp, Palette.Accent.copy(alpha = 0.55f), shape) else Modifier)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(tile.icon, null, tint = if (on) Palette.AccentText else Palette.Dim, modifier = Modifier.size(24.dp))
        Text(
            stringResource(tile.label),
            style = MaterialTheme.typography.labelLarge.copy(shadow = TextLift),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Text(
            tile.count.toString(),
            fontFamily = GeistMono,
            fontWeight = FontWeight.SemiBold,
            style = MaterialTheme.typography.titleMedium,
            color = when {
                on -> Palette.AccentText
                tile.count == 0 -> Palette.Dim
                else -> Palette.Text
            },
        )
    }
}

/** An item whose reminder is due (danger) or due within a week (warn): opens it, or marks it renewed. */
@Composable
private fun RenewalRow(due: RenewalItem, onMark: () -> Unit, onClick: () -> Unit) {
    val item = due.item
    val days = due.renewal.daysLeft.toInt()
    val color = if (due.renewal.state == "due") Palette.Danger else Palette.Warn
    val line = when {
        days > 0 -> stringResource(R.string.renewal_in, days)
        days == 0 -> stringResource(R.string.renewal_due)
        else -> stringResource(R.string.renewal_late, -days)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .glass(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(start = 14.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ItemTile(item, size = 38.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(Icons.Outlined.Alarm, null, tint = color, modifier = Modifier.size(13.dp))
                Text(line, color = color, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        QuietButton(stringResource(R.string.renewal_mark), onMark)
    }
}

/** A login the audit leaves alone: opens it, or turns its warnings back on. */
@Composable
private fun IgnoredRow(item: Item, onUnignore: () -> Unit, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .glass(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(start = 14.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ItemTile(item, size = 38.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (item.subtitle.isNotBlank()) {
                Text(item.subtitle, color = Palette.Dim, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        IconButton(onClick = onUnignore) {
            Icon(Icons.Outlined.NotificationsActive, stringResource(R.string.tools_audit_unignore), tint = Palette.Dim)
        }
    }
}

@Composable
private fun IssueRow(issue: AuditIssue, onIgnore: () -> Unit, onClick: () -> Unit) {
    val item = issue.item
    val shape = RoundedCornerShape(14.dp)
    // The findings on one line, the serious ones tinted, no badges.
    val breached = issue.breached?.let { stringResource(R.string.tools_audit_chip_breached, NumberFormat.getIntegerInstance().format(it.toLong())) }
    val weak = issue.weak?.let { stringResource(if (it.toInt() == 0) R.string.strength_very_weak else R.string.strength_weak) }
    val reused = issue.reusedWith.toInt().takeIf { it > 0 }?.let { pluralStringResource(R.plurals.tools_audit_chip_reused, it, it) }
    val twoFa = if (issue.missing2fa) stringResource(R.string.tools_audit_chip_2fa) else null
    val old = issue.oldDays?.let { days ->
        val years = (days / 365).toInt().coerceAtLeast(1)
        pluralStringResource(R.plurals.tools_audit_chip_years, years, years)
    }
    val findings = buildAnnotatedString {
        listOf(breached to Palette.Danger, weak to Palette.Danger, reused to Palette.Warn, twoFa to Palette.Dim, old to Palette.Dim)
            .filter { it.first != null }
            .forEachIndexed { index, (text, color) ->
                if (index > 0) withStyle(SpanStyle(color = Palette.Dim)) { append("  ·  ") }
                withStyle(SpanStyle(color = color)) { append(text!!) }
            }
    }
    Row(
        Modifier
            .fillMaxWidth()
            .glass(shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ItemTile(item, size = 38.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (item.subtitle.isNotBlank()) {
                Text(item.subtitle, color = Palette.Dim, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text(findings, style = MaterialTheme.typography.labelMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            // When the library first saw the problem (the earliest finding still there).
            val since = listOfNotNull(issue.breachedSince, issue.weakSince, issue.reusedSince).filter { it > 0 }.minOrNull()
            if (since != null) {
                Text(
                    stringResource(R.string.tools_audit_found_since, remember(since) { foundDate(since) }),
                    color = Palette.Mute,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                )
            }
        }
        IconButton(onClick = onIgnore) {
            Icon(Icons.Outlined.NotificationsOff, stringResource(R.string.tools_audit_ignore), tint = Palette.Dim)
        }
        Icon(Icons.Outlined.ChevronRight, stringResource(R.string.tools_audit_fix), tint = Palette.Dim)
    }
}
