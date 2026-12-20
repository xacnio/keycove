package dev.xacnio.keycove.ui

import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Fingerprint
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.graphics.vector.ImageVector
import dev.xacnio.keycove.sync.Account
import dev.xacnio.keycove.sync.GoogleAuth
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.sync.Provider
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.AppIcons
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.backupNeedsSecretKey
import uniffi.keycove_mobile.createVault
import uniffi.keycove_mobile.createVaultPasswordOnly
import uniffi.keycove_mobile.isBackup
import uniffi.keycove_mobile.joinFromBackup
import uniffi.keycove_mobile.joinFromBackupPasswordOnly
import uniffi.keycove_mobile.normalizeSecretKey
import uniffi.keycove_mobile.checkNewMasterPassword
import uniffi.keycove_mobile.newPasswordRules
import uniffi.keycove_mobile.unlockPasswordOnly
import uniffi.keycove_mobile.vaultNeedsSecretKey
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.CheckBoxOutlineBlank
import androidx.compose.material.icons.outlined.RadioButtonChecked
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import java.io.ByteArrayOutputStream
import uniffi.keycove_mobile.passwordRating

/** The app icon chosen in the settings, as the home screen shows it. */
@Composable
fun Logo(size: Int = 64) {
    val context = LocalContext.current
    val icon = remember { AppIcons.current(context) }
    Image(painterResource(icon.preview), contentDescription = null, modifier = Modifier.size(size.dp))
}

/** Like [FormScreen], but its content is a lazy list: for long lists, composed as they scroll in. */
@Composable
fun LazyFormScreen(
    title: String,
    onBack: (() -> Unit)?,
    spacing: androidx.compose.ui.unit.Dp = 14.dp,
    state: androidx.compose.foundation.lazy.LazyListState = androidx.compose.foundation.lazy.rememberLazyListState(),
    content: androidx.compose.foundation.lazy.LazyListScope.() -> Unit,
) {
    onBack?.let { BackHandler(onBack = it) }
    Backdrop {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (onBack != null) {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                } else {
                    Spacer(Modifier.size(16.dp))
                }
                Text(title, style = MaterialTheme.typography.titleLarge.copy(shadow = TextLift))
            }
            val room = LocalBarRoom.current
            Box(Modifier.fillMaxWidth().weight(1f)) {
                androidx.compose.foundation.lazy.LazyColumn(
                    Modifier.fillMaxSize(),
                    state = state,
                    contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 24.dp + room),
                    verticalArrangement = Arrangement.spacedBy(spacing),
                    content = content,
                )
                FastScroller(state, bottomPadding = room)
            }
        }
    }
}

/** A screen with a title, scrolling content, above the keyboard. */
@Composable
fun FormScreen(title: String, onBack: (() -> Unit)?, scrollable: Boolean = true, content: @Composable ColumnScope.() -> Unit) {
    onBack?.let { BackHandler(onBack = it) }
    Backdrop {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .imePadding(),
        ) {
            Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (onBack != null) {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                } else {
                    Spacer(Modifier.size(16.dp))
                }
                Text(title, style = MaterialTheme.typography.titleLarge.copy(shadow = TextLift))
            }
            if (scrollable) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    content()
                    Spacer(Modifier.height(24.dp + LocalBarRoom.current))
                }
            } else {
                // Fills the screen down to the floating bar; the content lays itself out in it.
                Column(
                    Modifier
                        .fillMaxSize()
                        .padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 16.dp + LocalBarRoom.current),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                    content = content,
                )
            }
        }
    }
}

@Composable
fun SetupFlow() {
    var step by rememberSaveable { mutableStateOf("welcome") }
    var secretKey by rememberSaveable { mutableStateOf("") }
    when (step) {
        "create" -> CreateScreen(onBack = { step = "welcome" }, onCreated = { key ->
            // A password-only vault has no Secret Key to show: straight into the vault.
            if (key == null) {
                Onboarding.setupFinished()
                Session.refresh()
            } else {
                secretKey = key
                step = "key"
            }
        })
        "key" -> SecretKeyScreen(secretKey) {
            secretKey = ""
            Onboarding.setupFinished()
            Session.refresh()
        }
        "restore" -> RestoreScreen(onBack = { step = "welcome" })
        else -> WelcomeScreen(onCreate = { step = "create" }, onRestore = { step = "restore" })
    }
}

@Composable
private fun WelcomeScreen(onCreate: () -> Unit, onRestore: () -> Unit) {
    Backdrop {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.weight(1f))
            Logo(84)
            Spacer(Modifier.height(24.dp))
            Text("Keycove", style = MaterialTheme.typography.headlineLarge.copy(shadow = TextLift))
            Spacer(Modifier.height(8.dp))
            Text(
                stringResource(R.string.welcome_tagline),
                color = Palette.Dim,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.widthIn(max = 320.dp),
            )
            Spacer(Modifier.weight(1.2f))
            PrimaryButton(stringResource(R.string.create_vault), onCreate, Modifier.fillMaxWidth())
            Spacer(Modifier.height(10.dp))
            QuietButton(stringResource(R.string.have_keycove), onRestore, Modifier.fillMaxWidth())
            // A new profile's setup can be given up, back to the profile it was added from.
            CancelSetupButton(Modifier.fillMaxWidth().padding(top = 4.dp))
        }
    }
}

@Composable
private fun CreateScreen(onBack: () -> Unit, onCreated: (String?) -> Unit) {
    var password by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    // Default to the strongest: a Secret Key plus the password. "Password only" is the opt-in.
    var passwordOnly by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    // The library's rules for a new master password (at least 10 characters; with no Secret Key
    // also at least a fair one) and its words for what is wrong; creating checks them again.
    val problem = remember(password, passwordOnly) { checkNewMasterPassword(password.toByteArray(), password.toByteArray(), passwordOnly) }
    val blocked = problem != null
    val mismatch = again.isNotEmpty() && again != password
    val mismatchText = remember(password, again, passwordOnly) {
        checkNewMasterPassword(password.toByteArray(), again.toByteArray(), passwordOnly)?.takeIf { it.key == "mismatch" }?.message
    }
    val create = {
        if (!blocked && !mismatch && again == password && !busy) {
            busy = true
            scope.launch {
                try {
                    if (passwordOnly) {
                        Session.work { createVaultPasswordOnly(password.toByteArray()) }
                        onCreated(null)
                    } else {
                        val key = Session.work { createVault(password.toByteArray()) }
                        Keys.saveSecretKey(key)
                        onCreated(key)
                    }
                } catch (failed: KeycoveException) {
                    error = failed.message
                    busy = false
                }
            }
        }
    }
    var stage by rememberSaveable { mutableStateOf(1) }
    FormScreen(stringResource(R.string.create_vault), if (stage == 2) ({ stage = 1; again = "" }) else onBack) {
        StepDots(stage, if (passwordOnly) 2 else 3)
        if (stage == 1) {
            val next = { if (!blocked) stage = 2 }
            ChoiceRow(
                selected = !passwordOnly,
                title = stringResource(R.string.vault_type_highest),
                hint = stringResource(R.string.vault_type_highest_hint),
            ) { passwordOnly = false; error = null }
            ChoiceRow(
                selected = passwordOnly,
                title = stringResource(R.string.vault_type_simple),
                hint = stringResource(R.string.vault_type_simple_hint),
            ) { passwordOnly = true; error = null }
            Text(
                stringResource(if (passwordOnly) R.string.create_intro_simple else R.string.create_intro),
                color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift),
            )
            KcField(
                password, { password = it; error = null }, stringResource(R.string.master_password), secret = true,
                imeAction = ImeAction.Done, onDone = next,
            )
            if (password.isNotEmpty()) StrengthBar(remember(password) { passwordRating(password) })
            val minChars = remember { newPasswordRules().masterMinChars.toInt() }
            Text(
                when {
                    password.isEmpty() -> stringResource(R.string.password_min_chars, minChars)
                    problem != null -> problem.message
                    else -> stringResource(R.string.password_note)
                },
                color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
            )
            PrimaryButton(stringResource(R.string.setup_continue), next, Modifier.fillMaxWidth(), enabled = !blocked)
        } else {
            Text(stringResource(R.string.create_again_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            KcField(
                again, { again = it }, stringResource(R.string.master_password_again), Modifier.focusRequester(focus), secret = true,
                imeAction = ImeAction.Done, onDone = create,
                error = if (mismatch) mismatchText ?: stringResource(R.string.passwords_differ) else error,
            )
            PrimaryButton(
                stringResource(R.string.create), create, Modifier.fillMaxWidth(),
                enabled = !blocked && again == password, busy = busy,
            )
        }
    }
}

/** A tappable radio option: a title, a hint, and a filled dot when it is the one chosen. */
@Composable
private fun ChoiceRow(selected: Boolean, title: String, hint: String, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .glass(FieldShape)
            .border(1.dp, if (selected) Palette.Accent else Color.Transparent, FieldShape)
            .clickable(onClick = onClick)
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            if (selected) Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,
            null, tint = if (selected) Palette.AccentText else Palette.Dim,
        )
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall.copy(shadow = TextLift))
            Text(hint, color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
        }
    }
}

/** A tappable confirmation: a checkbox and a line the person must tick to go on. */
@Composable
private fun ConfirmRow(checked: Boolean, text: String, onToggle: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .clickable(onClick = onToggle)
            .padding(vertical = 8.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            if (checked) Icons.Outlined.CheckBox else Icons.Outlined.CheckBoxOutlineBlank,
            null, tint = if (checked) Palette.AccentText else Palette.Dim,
        )
        Text(text, Modifier.weight(1f), color = Palette.Text, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
    }
}

/** Draws the Secret Key onto a plain card and returns it as PNG bytes, to save as an image. */
private fun secretKeyImage(secretKey: String): ByteArray {
    val width = 1080
    val margin = 72f
    val background = Paint().apply { color = android.graphics.Color.rgb(17, 18, 24) }
    val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = android.graphics.Color.rgb(150, 155, 170)
        textSize = 40f
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.NORMAL)
    }
    val mono = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = android.graphics.Color.WHITE
        textSize = 58f
        typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
    }
    // The key wraps onto as many lines as it needs at this width.
    val maxLineWidth = width - margin * 2
    val lines = mutableListOf<String>()
    var line = StringBuilder()
    for (chunk in secretKey.split("-")) {
        val candidate = if (line.isEmpty()) chunk else "${line}-$chunk"
        if (mono.measureText(candidate) > maxLineWidth && line.isNotEmpty()) {
            lines.add("$line-")
            line = StringBuilder(chunk)
        } else {
            line = StringBuilder(candidate)
        }
    }
    if (line.isNotEmpty()) lines.add(line.toString())
    val lineHeight = 78f
    val height = (margin * 2 + 60f + lines.size * lineHeight + 40f).toInt()
    val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), background)
    canvas.drawText("Keycove · Secret Key", margin, margin + 40f, label)
    var y = margin + 60f + lineHeight
    for (text in lines) {
        canvas.drawText(text, margin, y, mono)
        y += lineHeight
    }
    val out = ByteArrayOutputStream()
    bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
    bitmap.recycle()
    return out.toByteArray()
}

/** Where the person is in a setup: a bar per step, the ones done lit, and "Step 2 of 3". */
@Composable
private fun StepDots(step: Int, total: Int) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (index in 1..total) {
                Box(
                    Modifier
                        .weight(1f)
                        .height(4.dp)
                        .clip(CircleShape)
                        .background(if (index <= step) Palette.Accent else Palette.ink(0.18f)),
                )
            }
        }
        Text(
            stringResource(R.string.setup_step, step, total),
            color = Palette.Dim,
            style = MaterialTheme.typography.labelMedium.copy(shadow = TextLift),
        )
    }
}

@Composable
private fun SecretKeyScreen(secretKey: String, onDone: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // Three confirmations: this key is critical, so a deliberate acknowledgement before the vault.
    var confirmed by rememberSaveable { mutableStateOf(listOf(false, false, false)) }
    val savedFailed = stringResource(R.string.key_image_failed)
    val savedOk = stringResource(R.string.key_image_saved)
    // The person picks where the PNG goes; the key waits here meanwhile.
    val saveImage = rememberLauncherForActivityResult(CreateDocument("image/png")) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                val png = secretKeyImage(secretKey)
                context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(png) }
                android.widget.Toast.makeText(context, savedOk, android.widget.Toast.LENGTH_SHORT).show()
            } catch (failed: Exception) {
                android.widget.Toast.makeText(context, savedFailed.format(failed.message.orEmpty()), android.widget.Toast.LENGTH_LONG).show()
            }
        }
    }
    val imageName = stringResource(R.string.key_image_name)
    FormScreen(stringResource(R.string.secret_key), null) {
        StepDots(3, 3)
        Text(stringResource(R.string.secret_key_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
        Panel {
            Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(secretKey, fontFamily = GeistMono, fontSize = 17.sp, lineHeight = 26.sp, color = Palette.Text)
                Row(horizontalArrangement = Arrangement.spacedBy(18.dp)) {
                    Row(
                        Modifier
                            .clip(FieldShape)
                            .clickable { Clipboard.copy(context, "Secret Key", secretKey, secret = true) }
                            .padding(vertical = 6.dp, horizontal = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(Icons.Outlined.ContentCopy, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
                        Text(stringResource(R.string.copy), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge.copy(shadow = TextLift))
                    }
                    Row(
                        Modifier
                            .clip(FieldShape)
                            .clickable { saveImage.launch(imageName) }
                            .padding(vertical = 6.dp, horizontal = 2.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(Icons.Outlined.Image, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
                        Text(stringResource(R.string.save_image), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge.copy(shadow = TextLift))
                    }
                }
            }
        }
        Text(stringResource(R.string.secret_key_note), color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
        val checks = listOf(R.string.confirm_wrote_down, R.string.confirm_no_recovery, R.string.confirm_needed_elsewhere)
        checks.forEachIndexed { index, res ->
            ConfirmRow(confirmed[index], stringResource(res)) {
                confirmed = confirmed.toMutableList().also { it[index] = !it[index] }
            }
        }
        PrimaryButton(stringResource(R.string.go_to_vault), onDone, Modifier.fillMaxWidth(), enabled = confirmed.all { it })
    }
}

@Composable
private fun RestoreScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    // 1: where the vault is; 2: the password and Secret Key that open it.
    var stage by rememberSaveable { mutableStateOf(1) }
    var file by remember { mutableStateOf<ByteArray?>(null) }
    // From a sync provider: every vault in the account, newest first (file is the first one's).
    var vaults by remember { mutableStateOf<List<CloudSync.Found>>(emptyList()) }
    // The one picked among them (the newest at first): tried first, the others after it.
    var chosen by remember { mutableStateOf(0) }
    var fileName by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var secretKey by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val notBackup = stringResource(R.string.not_a_backup)
    val badKey = stringResource(R.string.bad_secret_key)
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        fileName = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: uri.lastPathSegment.orEmpty()
        if (bytes != null && isBackup(bytes)) {
            file = bytes
            error = null
            stage = 2
        } else {
            file = null
            error = notBackup
        }
    }
    // The account the vault was found in, to keep syncing with once joined.
    var source by remember { mutableStateOf<Account?>(null) }
    var finding by remember { mutableStateOf<Provider?>(null) }
    var cancelApple by remember { mutableStateOf<(() -> Unit)?>(null) }
    DisposableEffect(Unit) {
        onDispose { cancelApple?.invoke() }
    }
    val noVault = stringResource(R.string.drive_no_vault)
    val noAppleVault = stringResource(R.string.icloud_no_vault)
    // [open] signs in (off the main thread); the account is searched on the sync thread.
    val look: (Provider, suspend () -> Account) -> Unit = { provider, open ->
        finding = provider
        scope.launch {
            try {
                val account = open()
                val found = CloudSync.findVaults(account)
                val newest = found.firstOrNull()
                if (newest == null) {
                    error = if (provider == Provider.ICloud) noAppleVault else noVault
                } else {
                    vaults = found
                    chosen = 0
                    file = newest.snapshot
                    val synced = syncedAgo(newest.modified)
                    fileName = if (found.size > 1) {
                        context.resources.getQuantityString(R.plurals.drive_found_many, found.size, found.size)
                    } else {
                        context.resources.getQuantityString(R.plurals.drive_found, newest.devices, newest.devices) +
                            if (synced.isEmpty()) "" else " · $synced"
                    }
                    source = account
                    error = null
                    stage = 2
                }
            } catch (failed: Exception) {
                error = CloudSync.errorText(failed)
            }
            finding = null
        }
    }
    val googleSignIn = GoogleAuth.rememberSignIn(
        onToken = { token -> look(Provider.Google) { CloudSync.google(token) } },
        onError = { message -> if (message != null) error = message },
    )

    // Tapped again while the browser waits: stop waiting.
    fun fromApple() {
        if (cancelApple != null) {
            cancelApple?.invoke()
            cancelApple = null
            finding = null
            return
        }
        finding = Provider.ICloud
        cancelApple = CloudSync.signInApple(
            context,
            onSignedIn = { account ->
                cancelApple = null
                look(Provider.ICloud) { account }
            },
            onError = { message ->
                cancelApple = null
                finding = null
                error = message
            },
        )
    }
    // Several vaults in the account: the person picks one (masked names), the others stay a fallback.
    val picking = source != null && vaults.size > 1
    // The vaults to try, the chosen one first, each with whether a Secret Key protects it.
    val tries: List<Pair<ByteArray, Boolean>> = remember(file, vaults, chosen, source) {
        if (source != null && vaults.isNotEmpty()) {
            val first = vaults.getOrElse(chosen) { vaults.first() }
            (listOf(first) + vaults.filter { it !== first }).map { it.snapshot to it.needsSecretKey }
        } else {
            listOfNotNull(file?.let { it to backupNeedsSecretKey(it) })
        }
    }
    // The key field shows when the chosen vault needs one (without a picker: when any of them does);
    // it may stay empty while some vault opens with the password alone.
    val needsKey = if (picking) tries.first().second else tries.isEmpty() || tries.any { it.second }
    val keyRequired = tries.isEmpty() || tries.all { it.second }
    val restore = restore@{
        if (file == null || busy) return@restore
        val typed = secretKey.takeIf { needsKey && it.isNotBlank() }
        val key = typed?.let { normalizeSecretKey(it) }
        if ((typed != null && key == null) || (key == null && keyRequired)) {
            error = badKey
            return@restore
        }
        val candidates = tries
        val secret = password
        busy = true
        scope.launch {
            try {
                // A two-secret vault needs its key; a password-only one is opened by the password alone.
                var failure: KeycoveException? = null
                val usedKey: Boolean? = Session.work {
                    // The first vault these credentials open; wrong for all of them: the last error.
                    for ((candidate, needs) in candidates) {
                        if (needs && key == null) continue
                        try {
                            if (needs) joinFromBackup(candidate, secret.toByteArray(), key!!)
                            else joinFromBackupPasswordOnly(candidate, secret.toByteArray())
                            return@work needs
                        } catch (wrong: KeycoveException.WrongCredentials) {
                            failure = wrong
                        }
                    }
                    null
                }
                if (usedKey == null) {
                    error = failure?.message ?: badKey
                    busy = false
                    return@launch
                }
                if (usedKey) key?.let { Keys.saveSecretKey(it) }
                source?.let { CloudSync.joined(it) }
                Onboarding.setupFinished()
                Session.refresh()
            } catch (failed: KeycoveException) {
                error = failed.message
                busy = false
            }
        }
    }
    FormScreen(stringResource(R.string.restore_title), if (stage == 2) ({ stage = 1; error = null }) else onBack) {
        StepDots(stage, 2)
        if (stage == 1) {
            Text(stringResource(R.string.restore_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift))
            CloudSourceRow(
                Icons.Outlined.CloudSync,
                if (source?.provider == Provider.Google) fileName else stringResource(R.string.join_drive),
                if (source?.provider == Provider.Google) null else stringResource(R.string.join_drive_hint),
                chosen = source?.provider == Provider.Google,
                busy = finding == Provider.Google,
                enabled = finding == null,
            ) { googleSignIn(true) }
            if (CloudSync.icloudAvailable) {
                CloudSourceRow(
                    Icons.Outlined.Cloud,
                    if (source?.provider == Provider.ICloud) fileName else stringResource(R.string.join_icloud),
                    when {
                        source?.provider == Provider.ICloud -> null
                        cancelApple != null -> stringResource(R.string.icloud_waiting_browser)
                        else -> stringResource(R.string.join_drive_hint)
                    },
                    chosen = source?.provider == Provider.ICloud,
                    busy = finding == Provider.ICloud,
                    enabled = finding == null || cancelApple != null,
                ) { fromApple() }
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .glass(FieldShape)
                    .border(1.dp, if (file != null && source == null) Palette.Accent else Color.Transparent, FieldShape)
                    .clickable { source = null; vaults = emptyList(); pick.launch(arrayOf("*/*")) }
                    .padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val fromFile = file != null && source == null
                Icon(Icons.Outlined.Description, null, tint = if (fromFile) Palette.AccentText else Palette.Dim)
                Column(Modifier.weight(1f)) {
                    Text(
                        if (fromFile) fileName else stringResource(R.string.choose_backup),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    if (!fromFile) Text(stringResource(R.string.choose_backup_hint), color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
                }
            }
            error?.let { Text(it, color = Palette.Danger, style = MaterialTheme.typography.bodySmall) }
        } else {
            Text(
                stringResource(if (needsKey) R.string.restore_creds_intro else R.string.restore_creds_intro_simple),
                color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift),
            )
            // What was found, a tap goes back to choose again.
            CloudSourceRow(
                when (source?.provider) {
                    Provider.Google -> Icons.Outlined.CloudSync
                    Provider.ICloud -> Icons.Outlined.Cloud
                    else -> Icons.Outlined.Description
                },
                stringResource(R.string.restore_found),
                fileName,
                chosen = true,
                busy = false,
                enabled = !busy,
            ) { stage = 1; error = null }
            if (picking) {
                Text(stringResource(R.string.join_pick_title), style = MaterialTheme.typography.titleMedium.copy(shadow = TextLift))
                Text(stringResource(R.string.join_pick_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
                vaults.forEachIndexed { index, vault ->
                    VaultPickRow(vault, selected = index == chosen, enabled = !busy) {
                        chosen = index
                        file = vault.snapshot
                        error = null
                    }
                }
            }
            KcField(
                password, { password = it; error = null }, stringResource(R.string.master_password), secret = true,
                imeAction = if (needsKey) ImeAction.Next else ImeAction.Done, onDone = if (needsKey) null else restore,
                error = if (needsKey) null else error,
            )
            if (needsKey) {
                KcField(
                    secretKey, { secretKey = it; error = null }, stringResource(R.string.secret_key), mono = true,
                    imeAction = ImeAction.Done, onDone = restore, error = error,
                )
            }
            PrimaryButton(
                stringResource(R.string.restore), restore, Modifier.fillMaxWidth(),
                enabled = file != null && password.isNotEmpty() && (!keyRequired || secretKey.isNotBlank()), busy = busy,
            )
        }
    }
}

/** "3 hours ago" for an RFC 3339 time; empty when it can't be read. */
private fun syncedAgo(modified: String): String = runCatching {
    android.text.format.DateUtils.getRelativeTimeSpanString(
        java.time.Instant.parse(modified).toEpochMilli(), System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS,
    ).toString()
}.getOrDefault("")

/**
 * One vault found in the account, to pick when there are several: its profile's colour, its
 * masked name ("Unnamed vault" when no device wrote one), when it last synced and on how many
 * devices, and whether it needs a Secret Key.
 */
@Composable
private fun VaultPickRow(vault: CloudSync.Found, selected: Boolean, enabled: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .glass(FieldShape)
            .border(1.dp, if (selected) Palette.Accent else Color.Transparent, FieldShape)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val dot = vault.color?.let { Color(0xFF000000.toInt() or it.toInt()) }
        Box(
            Modifier
                .size(12.dp)
                .clip(CircleShape)
                .background(dot ?: Palette.Dim.copy(alpha = 0.3f)),
        )
        Column(Modifier.weight(1f)) {
            val label = vault.label?.takeIf { it.isNotBlank() }
            Text(
                label ?: stringResource(R.string.join_unnamed_vault),
                color = if (label != null) Color.Unspecified else Palette.Dim,
                style = MaterialTheme.typography.titleSmall.copy(shadow = TextLift),
            )
            Text(
                pluralStringResource(R.plurals.join_vault_detail, vault.devices, syncedAgo(vault.modified), vault.devices),
                color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift),
            )
        }
        if (vault.needsSecretKey) {
            Text(
                stringResource(R.string.secret_key),
                color = Palette.AccentText,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    .clip(RoundedCornerShape(50))
                    .background(Palette.Accent.copy(alpha = 0.15f))
                    .padding(horizontal = 8.dp, vertical = 3.dp),
            )
        }
        Icon(
            if (selected) Icons.Outlined.RadioButtonChecked else Icons.Outlined.RadioButtonUnchecked,
            null, tint = if (selected) Palette.AccentText else Palette.Dim,
        )
    }
}

/** A sync provider to set up from: its name and a hint, or what was found there once [chosen]. */
@Composable
private fun CloudSourceRow(
    icon: ImageVector,
    title: String,
    hint: String?,
    chosen: Boolean,
    busy: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .glass(FieldShape)
            .border(1.dp, if (chosen) Palette.Accent else Color.Transparent, FieldShape)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, null, tint = if (chosen) Palette.AccentText else Palette.Dim)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall.copy(shadow = TextLift))
            if (hint != null) Text(hint, color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift))
        }
        if (busy) CircularProgressIndicator(Modifier.size(20.dp), color = Palette.AccentText, strokeWidth = 2.dp)
    }
}

/**
 * The lock screen. Offers the fingerprint right away when it is set up.
 *
 * [onBiometric] starts the system prompt and calls back when the person turns to the master
 * password instead (with a message after an error); the password field then takes the focus.
 */
@Composable
fun UnlockScreen(
    biometricAvailable: Boolean,
    onBiometric: (onFallback: (String?) -> Unit) -> Unit,
    subtitle: String? = null,
    onUnlocked: () -> Unit = { Session.refresh() },
    /** Inside a [BottomSheet]: no backdrop or status bar room of its own. */
    compact: Boolean = false,
) {
    var password by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var resetting by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val noKey = stringResource(R.string.secret_key_missing)
    // A password-only vault is opened by the password alone; a two-secret one needs its key too.
    val needsKey = remember { vaultNeedsSecretKey() }
    val unlock = unlock@{
        if (password.isEmpty() || busy) return@unlock
        val key = if (needsKey) Keys.secretKey() else null
        if (needsKey && key == null) {
            error = noKey
            return@unlock
        }
        busy = true
        scope.launch {
            try {
                Session.work {
                    if (key != null) uniffi.keycove_mobile.unlock(password.toByteArray(), key)
                    else unlockPasswordOnly(password.toByteArray())
                }
                password = ""
                onUnlocked()
            } catch (failed: KeycoveException) {
                error = failed.message
            }
            busy = false
        }
    }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val fallback: (String?) -> Unit = { message ->
        if (message != null) error = message
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(biometricAvailable) {
        if (biometricAvailable) onBiometric(fallback) else focus.requestFocus()
    }
    val body: @Composable () -> Unit = {
        Column(
            Modifier
                .fillMaxSize()
                .then(if (compact) Modifier else Modifier.statusBarsPadding())
                .navigationBarsPadding()
                .then(if (compact) Modifier else Modifier.imePadding())
                .verticalScroll(rememberScrollState())
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.height(if (compact) 8.dp else 72.dp))
            // With more than one profile: which vault this is, and the way to another.
            if (!compact) ProfileSwitcher(Modifier.padding(bottom = 20.dp))
            Logo(if (compact) 54 else 68)
            Spacer(Modifier.height(if (compact) 14.dp else 20.dp))
            Text(stringResource(R.string.welcome_back), style = MaterialTheme.typography.headlineSmall.copy(shadow = TextLift))
            Spacer(Modifier.height(6.dp))
            Text(subtitle ?: stringResource(R.string.unlock_hint), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift), textAlign = TextAlign.Center)
            Spacer(Modifier.height(32.dp))
            KcField(
                password, { password = it; error = null }, stringResource(R.string.master_password),
                Modifier.focusRequester(focus), secret = true, imeAction = ImeAction.Go, onDone = unlock, error = error,
            )
            Spacer(Modifier.height(16.dp))
            PrimaryButton(stringResource(R.string.unlock), unlock, Modifier.fillMaxWidth(), enabled = password.isNotEmpty(), busy = busy)
            if (biometricAvailable) {
                Spacer(Modifier.height(20.dp))
                Row(
                    Modifier
                        .glass(FieldShape)
                        .clickable { error = null; onBiometric(fallback) }
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(Icons.Outlined.Fingerprint, null, tint = Palette.AccentText)
                    Text(stringResource(R.string.use_biometric), color = Palette.AccentText, fontWeight = FontWeight.SemiBold)
                }
            }
            if (!compact) {
                Spacer(Modifier.height(28.dp))
                Text(
                    stringResource(R.string.reset_link),
                    color = Palette.Dim,
                    style = MaterialTheme.typography.bodySmall,
                    textAlign = TextAlign.Center,
                    modifier = Modifier
                        .clip(FieldShape)
                        .clickable { resetting = true }
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                )
            }
        }
    }
    if (compact) body() else Backdrop { body() }
    if (resetting) ResetDialog { resetting = false }
}
