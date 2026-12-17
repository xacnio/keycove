package dev.xacnio.keycove.ui.tools

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.FormScreen
import dev.xacnio.keycove.ui.ItemTile
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.BreachInfo
import uniffi.keycove_mobile.EmailEntry
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.emailAddresses
import uniffi.keycove_mobile.parseEmailBreaches
import uniffi.keycove_mobile.vaultId
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.text.NumberFormat

/** What the breach check found for one address. `null` breaches: it couldn't be checked. */
private class Outcome(val breaches: List<BreachInfo>?)

/** XposedOrNot said to slow down; [seconds] until it takes questions again, when it said. */
private class Limited(val seconds: Long?) : IOException("limited")

/**
 * The answers of the checks so far, kept while the app runs and the same vault is open, so a
 * check stopped by the hourly limit goes on later from where it stopped.
 */
private object EmailMemory {
    var vault: String? = null
    val results = mutableStateMapOf<String, Outcome>()

    fun ensure() {
        val current = vaultId()
        if (vault != current) {
            results.clear()
            vault = current
        }
    }
}

/** Two requests a second at most, as XposedOrNot's free tier asks. */
private const val PAUSE_MS = 700L

/** One address's breaches from XposedOrNot. The address itself is sent: it has no hashed lookup. */
private fun fetchBreaches(address: String): List<BreachInfo> {
    val query = URLEncoder.encode(address.trim(), "UTF-8").replace("+", "%20")
    val connection = URL("https://api.xposedornot.com/v1/breach-analytics?email=$query").openConnection() as HttpURLConnection
    return try {
        connection.connectTimeout = 15_000
        connection.readTimeout = 20_000
        connection.useCaches = false
        connection.setRequestProperty("Accept", "application/json")
        connection.setRequestProperty("User-Agent", "Keycove-Android")
        when (val code = connection.responseCode) {
            429 -> throw Limited(connection.getHeaderField("Retry-After")?.trim()?.toLongOrNull())
            // How it says "no data found".
            404 -> emptyList()
            in 200..299 -> {
                val body = connection.inputStream.bufferedReader().use { it.readText() }
                parseEmailBreaches(body) ?: throw IOException("unreadable answer")
            }
            else -> throw IOException("HTTP $code")
        }
    } finally {
        connection.disconnect()
    }
}

/** Every email address in the vault, the items using each, and (when asked) their breaches. */
@Composable
fun EmailsScreen(onBack: () -> Unit, onOpen: (String) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val items by Session.itemList.collectAsState()
    var list by remember { mutableStateOf<List<EmailEntry>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(false) }
    var checking by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf(0 to 0) }
    var asking by remember { mutableStateOf<List<String>?>(null) }
    val expanded = remember { mutableStateListOf<String>() }
    remember { EmailMemory.ensure() }
    val results = EmailMemory.results

    val loadFailed = stringResource(R.string.tools_emails_load_failed)
    val checkFailed = stringResource(R.string.tools_emails_check_failed)
    val limitedLater = stringResource(R.string.tools_emails_limited)
    val noneFound = stringResource(R.string.tools_emails_none_found)
    val copied = stringResource(R.string.copied)

    suspend fun load() {
        loading = true
        try {
            list = Session.work { emailAddresses() }
            error = null
        } catch (failed: KeycoveException) {
            error = loadFailed.format(failed.message.orEmpty())
        } finally {
            loading = false
        }
    }

    fun check(addresses: List<String>) {
        if (checking || addresses.isEmpty()) return
        checking = true
        error = null
        progress = 0 to addresses.size
        scope.launch {
            var foundAny = false
            try {
                for ((index, address) in addresses.withIndex()) {
                    if (index > 0) delay(PAUSE_MS)
                    try {
                        val breaches = withContext(Dispatchers.IO) { fetchBreaches(address) }
                        foundAny = foundAny || breaches.isNotEmpty()
                        results[address] = Outcome(breaches)
                    } catch (limited: Limited) {
                        // Every later address would hit the same limit.
                        val minutes = limited.seconds?.let { ((it + 59) / 60).coerceAtLeast(1) }
                        error = if (minutes != null) context.resources.getQuantityString(R.plurals.tools_emails_limited_in, minutes.toInt(), minutes.toInt()) else limitedLater
                        break
                    } catch (failed: kotlinx.coroutines.CancellationException) {
                        throw failed
                    } catch (failed: Exception) {
                        results[address] = Outcome(null)
                        error = checkFailed.format(failed.message ?: failed.javaClass.simpleName)
                    }
                    progress = (index + 1) to addresses.size
                }
                if (!foundAny && error == null && addresses.size > 1) toast(noneFound)
            } finally {
                checking = false
            }
        }
    }

    LaunchedEffect(items) { load() }

    asking?.let { addresses ->
        AlertDialog(
            onDismissRequest = { asking = null },
            containerColor = Palette.Surface,
            icon = { Icon(Icons.Outlined.Public, null, tint = Palette.AccentText) },
            title = { Text(stringResource(R.string.tools_emails_breach_title)) },
            text = { Text(stringResource(R.string.tools_emails_breach_explain), color = Palette.Dim) },
            confirmButton = {
                TextButton(onClick = {
                    asking = null
                    check(addresses)
                }) { Text(stringResource(R.string.tools_audit_breach_go), color = Palette.AccentText) }
            },
            dismissButton = {
                TextButton(onClick = { asking = null }) { Text(stringResource(R.string.cancel), color = Palette.Dim) }
            },
        )
    }

    FormScreen(stringResource(R.string.tools_emails_title), onBack) {
        val shown = list.orEmpty()
        val unchecked = shown.map { it.address }.filter { results[it]?.breaches == null }
        val checked = shown.size - unchecked.size
        val breached = shown.count { results[it.address]?.breaches?.isNotEmpty() == true }
        Text(stringResource(R.string.tools_emails_intro), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        if (shown.isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SecondaryButton(
                    when {
                        checking -> stringResource(R.string.tools_audit_checking_count, progress.first, progress.second)
                        checked > 0 && unchecked.isNotEmpty() -> stringResource(R.string.tools_emails_check_rest, unchecked.size)
                        checked > 0 -> stringResource(R.string.tools_emails_check_again)
                        else -> stringResource(R.string.tools_audit_breach_button)
                    },
                    onClick = { asking = unchecked.ifEmpty { shown.map { it.address } } },
                    modifier = Modifier.weight(1f),
                    icon = Icons.Outlined.Public,
                    enabled = !checking && !loading,
                )
                SecondaryButton(
                    stringResource(R.string.tools_audit_rescan),
                    onClick = { scope.launch { load() } },
                    icon = Icons.Outlined.Refresh,
                    enabled = !checking && !loading,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(stringResource(R.string.tools_emails_credit), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            Text(
                "XposedOrNot",
                color = Palette.AccentText,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.clickable {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://xposedornot.com")))
                },
            )
        }
        error?.let { Note(it, Palette.Danger) }
        if (checked > 0) {
            Text(
                if (breached == 0) {
                    pluralStringResource(R.plurals.tools_emails_checked_clean, checked, checked)
                } else {
                    pluralStringResource(R.plurals.tools_emails_checked_found, checked, checked, breached)
                },
                color = if (breached == 0) Palette.Success else Palette.Danger,
                style = MaterialTheme.typography.bodyMedium,
            )
        }

        val current = list
        if (current == null) {
            if (loading) {
                Box(Modifier.fillMaxWidth().padding(top = 40.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = Palette.Accent)
                }
            }
        } else {
            Panel {
                if (current.isEmpty()) {
                    Column(
                        Modifier.fillMaxWidth().padding(vertical = 32.dp, horizontal = 16.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(Icons.Outlined.Email, null, tint = Palette.Mute, modifier = Modifier.size(30.dp))
                        Text(stringResource(R.string.tools_emails_empty_title), style = MaterialTheme.typography.titleSmall)
                        Text(stringResource(R.string.tools_emails_empty_text), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                    }
                } else {
                    current.forEachIndexed { index, entry ->
                        if (index > 0) Rule()
                        val open = entry.address in expanded
                        EmailRow(
                            entry,
                            results[entry.address],
                            open,
                            onToggle = { if (open) expanded.remove(entry.address) else expanded.add(entry.address) },
                            onCopy = {
                                Clipboard.copy(context, "Email", entry.address, secret = false)
                                toast(copied)
                            },
                            onCheck = { if (!checking) asking = listOf(entry.address) },
                            onOpen = onOpen,
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EmailRow(
    entry: EmailEntry,
    outcome: Outcome?,
    open: Boolean,
    onToggle: () -> Unit,
    onCopy: () -> Unit,
    onCheck: () -> Unit,
    onOpen: (String) -> Unit,
) {
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(onClick = onToggle)
                .padding(start = 14.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                Modifier.size(38.dp).clip(RoundedCornerShape(10.dp)).background(Palette.AccentText.copy(alpha = 0.12f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Outlined.Email, null, tint = Palette.AccentText, modifier = Modifier.size(19.dp))
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(entry.address, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        pluralStringResource(R.plurals.tools_emails_used_in, entry.uses.size, entry.uses.size),
                        color = Palette.Mute,
                        style = MaterialTheme.typography.bodySmall,
                    )
                    when {
                        outcome == null -> {}
                        outcome.breaches == null -> Chip(stringResource(R.string.tools_emails_failed), Palette.Warn)
                        outcome.breaches.isEmpty() -> Chip(stringResource(R.string.tools_emails_clean), Palette.Success)
                        else -> Chip(
                            pluralStringResource(R.plurals.tools_emails_breaches, outcome.breaches.size, outcome.breaches.size),
                            Palette.Danger,
                        )
                    }
                }
            }
            IconButton(onClick = onCopy) {
                Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.Dim, modifier = Modifier.size(19.dp))
            }
            IconButton(onClick = onCheck) {
                Icon(Icons.Outlined.Public, stringResource(R.string.tools_audit_breach_button), tint = Palette.Dim, modifier = Modifier.size(19.dp))
            }
            Icon(if (open) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, null, tint = Palette.Mute)
        }
        if (open) {
            Column(
                Modifier.fillMaxWidth().padding(start = 14.dp, end = 14.dp, bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(stringResource(R.string.tools_emails_used_in_title), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                entry.uses.forEach { used ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).clickable { onOpen(used.item.id) }.padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        ItemTile(used.item.title, used.item.kind, size = 30.dp)
                        Text(
                            used.item.title.ifBlank { stringResource(R.string.untitled) },
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(used.place, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                        Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute, modifier = Modifier.size(18.dp))
                    }
                }
                val breaches = outcome?.breaches.orEmpty()
                if (breaches.isNotEmpty()) {
                    Text(stringResource(R.string.tools_emails_known_breaches), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                    breaches.forEach { BreachCard(it) }
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BreachCard(breach: BreachInfo) {
    val shape = RoundedCornerShape(10.dp)
    val facts = buildList {
        if (breach.domain.isNotBlank()) add(breach.domain)
        if (breach.year.isNotBlank()) add(breach.year)
        if (breach.records > 0u) {
            val count = breach.records.toLong().coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
            add(pluralStringResource(R.plurals.tools_emails_accounts, count, NumberFormat.getIntegerInstance().format(breach.records.toLong())))
        }
    }
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Palette.Danger.copy(alpha = 0.06f))
            .border(1.dp, Palette.Danger.copy(alpha = 0.25f), shape)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(breach.name, style = MaterialTheme.typography.titleSmall)
            if (breach.passwordsReadable) Chip(stringResource(R.string.tools_emails_passwords_readable), Palette.Danger)
        }
        if (facts.isNotEmpty()) Text(facts.joinToString(" · "), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        if (breach.data.isNotEmpty()) {
            Text(stringResource(R.string.tools_emails_leaked, breach.data.joinToString(", ")), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun Chip(text: String, color: Color) {
    val shape = RoundedCornerShape(6.dp)
    Box(
        Modifier
            .clip(shape)
            .background(color.copy(alpha = 0.1f))
            .border(1.dp, color.copy(alpha = 0.3f), shape)
            .padding(horizontal = 7.dp, vertical = 2.dp),
    ) {
        Text(text, color = color, fontSize = 11.5.sp, fontWeight = FontWeight.Medium)
    }
}
