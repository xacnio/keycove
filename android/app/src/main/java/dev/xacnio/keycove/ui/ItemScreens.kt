package dev.xacnio.keycove.ui

import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Field
import uniffi.keycove_mobile.ItemDetail
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.LoginInput
import uniffi.keycove_mobile.TotpCode
import uniffi.keycove_mobile.generatePassword
import uniffi.keycove_mobile.itemDetail
import uniffi.keycove_mobile.passwordStrength
import uniffi.keycove_mobile.saveLogin
import uniffi.keycove_mobile.setFavorite
import uniffi.keycove_mobile.totpCode
import uniffi.keycove_mobile.trashItem

@Composable
private fun TopBar(onBack: () -> Unit, actions: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.back)) }
        Spacer(Modifier.weight(1f))
        actions()
    }
}

@Composable
fun ItemDetailScreen(id: String, onBack: () -> Unit, onEdit: () -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val toast = rememberToast(context)
    var detail by remember(id) { mutableStateOf<ItemDetail?>(null) }
    var version by remember { mutableIntStateOf(0) }
    var confirmDelete by remember { mutableStateOf(false) }
    LaunchedEffect(id, version) {
        detail = try {
            itemDetail(id)
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
            null
        }
    }
    val current = detail
    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            TopBar(onBack) {
                if (current != null) {
                    IconButton(onClick = {
                        setFavorite(id, !current.item.favorite)
                        Session.reload()
                        version++
                    }) {
                        Icon(
                            if (current.item.favorite) Icons.Outlined.Star else Icons.Outlined.StarOutline,
                            stringResource(R.string.favorite),
                            tint = if (current.item.favorite) Palette.Warn else Palette.Dim,
                        )
                    }
                    if (current.item.kind == "login") {
                        IconButton(onClick = onEdit) { Icon(Icons.Outlined.Edit, stringResource(R.string.edit), tint = Palette.Dim) }
                    }
                    IconButton(onClick = { confirmDelete = true }) {
                        Icon(Icons.Outlined.Delete, stringResource(R.string.move_to_trash), tint = Palette.Dim)
                    }
                }
            }
            if (current == null) return@Column
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    ItemTile(current.item.title, current.item.kind, size = 56.dp)
                    Column(Modifier.weight(1f)) {
                        Text(current.item.title.ifBlank { stringResource(R.string.untitled) }, style = MaterialTheme.typography.headlineSmall)
                        if (current.item.subtitle.isNotBlank()) {
                            Text(current.item.subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
                if (current.item.hasTotp) TotpPanel(id)
                if (current.fields.isNotEmpty()) {
                    Panel {
                        current.fields.forEachIndexed { index, field ->
                            if (index > 0) HorizontalDivider(color = Palette.Line, thickness = 1.dp)
                            FieldRow(field)
                        }
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (confirmDelete && current != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.move_to_trash_q)) },
            text = { Text(stringResource(R.string.move_to_trash_text, current.item.title)) },
            confirmButton = {
                QuietButton(stringResource(R.string.move_to_trash), {
                    trashItem(id)
                    Session.reload()
                    confirmDelete = false
                    onBack()
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { confirmDelete = false }, color = Palette.Dim) },
            containerColor = Palette.Surface,
        )
    }
}

@Composable
private fun TotpPanel(id: String) {
    val context = LocalContext.current
    var code by remember { mutableStateOf<TotpCode?>(null) }
    LaunchedEffect(id) {
        while (true) {
            code = try {
                totpCode(id)
            } catch (_: KeycoveException) {
                null
            }
            Session.touch()
            delay(1000)
        }
    }
    val now = code ?: return
    val low = now.remaining.toInt() <= 5
    Panel {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable { Clipboard.copy(context, "Code", now.code, secret = true) }
                .padding(18.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.one_time_code), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                Spacer(Modifier.height(4.dp))
                val half = now.code.length / 2
                Text(
                    now.code.substring(0, half) + " " + now.code.substring(half),
                    fontFamily = GeistMono,
                    fontSize = 30.sp,
                    letterSpacing = 2.sp,
                    color = if (low) Palette.Danger else Palette.Text,
                )
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                CountdownRing(now.remaining.toFloat() / now.period.toFloat(), low, 30.dp)
                Text("${now.remaining}s", color = Palette.Mute, style = MaterialTheme.typography.labelSmall)
            }
            Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.AccentText)
        }
    }
}

@Composable
private fun FieldRow(field: Field) {
    val context = LocalContext.current
    var shown by remember { mutableStateOf(!field.hidden) }
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 6.dp, top = 12.dp, bottom = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(field.label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                Spacer(Modifier.height(2.dp))
                Text(
                    if (shown) field.value else "•".repeat(minOf(field.value.length, 14)),
                    fontFamily = if (field.style == "password" || field.hidden) GeistMono else null,
                    style = MaterialTheme.typography.bodyLarge,
                    color = if (field.style == "url") Palette.AccentText else Palette.Text,
                )
            }
            if (field.hidden) {
                IconButton(onClick = { shown = !shown }) {
                    Icon(
                        if (shown) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility,
                        stringResource(if (shown) R.string.hide else R.string.show),
                        tint = Palette.Dim,
                    )
                }
            }
            if (field.style == "url") {
                IconButton(onClick = {
                    val url = if ("://" in field.value) field.value else "https://${field.value}"
                    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                }) {
                    Icon(Icons.AutoMirrored.Outlined.OpenInNew, stringResource(R.string.open), tint = Palette.Dim)
                }
            }
            IconButton(onClick = { Clipboard.copy(context, field.label, field.value, secret = field.hidden || field.style == "password") }) {
                Icon(Icons.Outlined.ContentCopy, stringResource(R.string.copy), tint = Palette.AccentText)
            }
        }
        if (field.key == "password") {
            Spacer(Modifier.height(8.dp))
            StrengthBar(passwordStrength(field.value).toInt(), Modifier.padding(end = 12.dp))
        }
    }
}

/** Adds a login (id null) or changes one. */
@Composable
fun EditLoginScreen(id: String?, onDone: (String?) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val values = remember { mutableStateMapOf("title" to "", "username" to "", "password" to "", "url" to "", "notes" to "", "totp" to "") }
    var hasTotp by remember { mutableStateOf(false) }
    var generator by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(id) {
        if (id == null) return@LaunchedEffect
        try {
            val detail = itemDetail(id)
            values["title"] = detail.item.title
            values["username"] = detail.username
            values["password"] = detail.password
            values["url"] = detail.item.urls.firstOrNull().orEmpty()
            values["notes"] = detail.notes
            hasTotp = detail.item.hasTotp
        } catch (failed: KeycoveException) {
            toast(failed.message.orEmpty())
        }
    }
    val save = save@{
        if (busy) return@save
        busy = true
        scope.launch {
            try {
                val saved = Session.work {
                    saveLogin(
                        LoginInput(
                            id = id,
                            title = values["title"].orEmpty(),
                            username = values["username"].orEmpty(),
                            password = values["password"].orEmpty(),
                            url = values["url"].orEmpty(),
                            packageName = null,
                            appName = null,
                            notes = values["notes"].orEmpty(),
                            totp = values["totp"].orEmpty().ifBlank { null },
                        ),
                    )
                }
                Session.reload()
                onDone(saved)
            } catch (failed: KeycoveException) {
                error = failed.message
                busy = false
            }
        }
    }
    FormScreen(stringResource(if (id == null) R.string.new_login else R.string.edit_login), onBack = { onDone(null) }) {
        KcField(values["title"].orEmpty(), { values["title"] = it }, stringResource(R.string.title))
        KcField(values["username"].orEmpty(), { values["username"] = it }, stringResource(R.string.username_or_email), keyboardType = KeyboardType.Email)
        KcField(
            values["password"].orEmpty(), { values["password"] = it }, stringResource(R.string.password), secret = true, mono = true,
            trailing = {
                IconButton(onClick = { generator = true }) {
                    Icon(Icons.Outlined.AutoAwesome, stringResource(R.string.generate), tint = Palette.AccentText)
                }
            },
        )
        val password = values["password"].orEmpty()
        if (password.isNotEmpty()) StrengthBar(passwordStrength(password).toInt())
        KcField(values["url"].orEmpty(), { values["url"] = it }, stringResource(R.string.website), keyboardType = KeyboardType.Uri)
        KcField(
            values["totp"].orEmpty(), { values["totp"] = it; error = null },
            stringResource(if (hasTotp) R.string.totp_secret_keep else R.string.totp_secret), mono = true, error = error,
        )
        KcField(
            values["notes"].orEmpty(), { values["notes"] = it }, stringResource(R.string.notes),
            singleLine = false, minLines = 3, imeAction = ImeAction.Default,
        )
        PrimaryButton(stringResource(R.string.save), save, Modifier.fillMaxWidth().imePadding(), busy = busy)
    }
    if (generator) {
        GeneratorDialog(onDismiss = { generator = false }) {
            values["password"] = it
            generator = false
        }
    }
}

@Composable
fun GeneratorDialog(onDismiss: () -> Unit, onUse: (String) -> Unit) {
    var length by remember { mutableStateOf(20f) }
    var digits by remember { mutableStateOf(true) }
    var symbols by remember { mutableStateOf(true) }
    var seed by remember { mutableIntStateOf(0) }
    val password = remember(length, digits, symbols, seed) {
        runCatching { generatePassword(length.toInt().toUInt(), digits, symbols) }.getOrDefault("")
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.generator)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    password,
                    fontFamily = GeistMono,
                    fontSize = 17.sp,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(FieldShape)
                        .background(Palette.Field)
                        .clickable { seed++ }
                        .padding(14.dp),
                )
                StrengthBar(passwordStrength(password).toInt())
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.length), modifier = Modifier.weight(1f))
                    Text(length.toInt().toString(), fontWeight = FontWeight.SemiBold)
                }
                Slider(
                    value = length, onValueChange = { length = it }, valueRange = 8f..64f,
                    colors = SliderDefaults.colors(thumbColor = Palette.Accent, activeTrackColor = Palette.Accent),
                )
                SwitchRow(stringResource(R.string.numbers), digits) { digits = it }
                SwitchRow(stringResource(R.string.symbols), symbols) { symbols = it }
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.use_password_this), { onUse(password) }) },
        dismissButton = { QuietButton(stringResource(R.string.regenerate), { seed++ }, color = Palette.Dim) },
    )
}

@Composable
fun SwitchRow(label: String, checked: Boolean, subtitle: String? = null, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable { onChange(!checked) }.padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge)
            if (subtitle != null) Text(subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            colors = SwitchDefaults.colors(checkedTrackColor = Palette.Accent, checkedThumbColor = androidx.compose.ui.graphics.Color.White),
        )
    }
}

@Composable
fun SmallIcon(icon: androidx.compose.ui.graphics.vector.ImageVector) {
    Icon(icon, null, tint = Palette.Dim, modifier = Modifier.size(20.dp))
}

/**
 * Adds ([id] null, a new item of [kind]) or edits any kind of item. Calls [onDone] with the
 * saved item's id, or null when the person backed out.
 */
@Composable
fun EditItemScreen(id: String?, kind: String?, onDone: (String?) -> Unit) = EditLoginScreen(id, onDone)
