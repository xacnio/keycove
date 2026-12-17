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
import kotlinx.coroutines.withContext
import kotlinx.coroutines.Dispatchers
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material.icons.outlined.CloudSync
import dev.xacnio.keycove.sync.GoogleAuth
import dev.xacnio.keycove.sync.CloudSync
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.createVault
import uniffi.keycove_mobile.isBackup
import uniffi.keycove_mobile.joinFromBackup
import uniffi.keycove_mobile.normalizeSecretKey
import uniffi.keycove_mobile.passwordStrength

@Composable
fun Logo(size: Int = 64) {
    Box(
        Modifier
            .size(size.dp)
            .clip(RoundedCornerShape((size * 0.28f).dp))
            .background(AccentBrush),
        contentAlignment = Alignment.Center,
    ) {
        Image(painterResource(R.drawable.ic_logo), contentDescription = null, modifier = Modifier.size((size * 0.62f).dp))
    }
}

/** A screen with a title, scrolling content, above the keyboard. */
@Composable
fun FormScreen(title: String, onBack: (() -> Unit)?, content: @Composable () -> Unit) {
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
                Text(title, style = MaterialTheme.typography.titleLarge)
            }
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                content()
                Spacer(Modifier.height(24.dp))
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
            secretKey = key
            step = "key"
        })
        "key" -> SecretKeyScreen(secretKey) {
            secretKey = ""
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
            Text("Keycove", style = MaterialTheme.typography.headlineLarge)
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
        }
    }
}

@Composable
private fun CreateScreen(onBack: () -> Unit, onCreated: (String) -> Unit) {
    var password by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val tooShort = password.length < 8
    val mismatch = again.isNotEmpty() && again != password
    val create = {
        if (!tooShort && !mismatch && again == password && !busy) {
            busy = true
            scope.launch {
                try {
                    val key = Session.work { createVault(password.toByteArray()) }
                    Keys.saveSecretKey(key)
                    onCreated(key)
                } catch (failed: KeycoveException) {
                    error = failed.message
                    busy = false
                }
            }
        }
    }
    FormScreen(stringResource(R.string.create_vault), onBack) {
        Text(stringResource(R.string.create_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        KcField(password, { password = it; error = null }, stringResource(R.string.master_password), secret = true)
        if (password.isNotEmpty()) StrengthBar(passwordStrength(password).toInt())
        KcField(
            again, { again = it }, stringResource(R.string.master_password_again), secret = true,
            imeAction = ImeAction.Done, onDone = create,
            error = if (mismatch) stringResource(R.string.passwords_differ) else error,
        )
        Text(
            stringResource(if (tooShort) R.string.password_min else R.string.password_note),
            color = Palette.Mute, style = MaterialTheme.typography.bodySmall,
        )
        PrimaryButton(
            stringResource(R.string.create), create, Modifier.fillMaxWidth(),
            enabled = !tooShort && again == password, busy = busy,
        )
    }
}

@Composable
private fun SecretKeyScreen(secretKey: String, onDone: () -> Unit) {
    val context = LocalContext.current
    FormScreen(stringResource(R.string.secret_key), null) {
        Text(stringResource(R.string.secret_key_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        Panel {
            Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(secretKey, fontFamily = GeistMono, fontSize = 17.sp, lineHeight = 26.sp, color = Palette.Text)
                Row(
                    Modifier
                        .clip(FieldShape)
                        .clickable { Clipboard.copy(context, "Secret Key", secretKey, secret = true) }
                        .padding(vertical = 6.dp, horizontal = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(Icons.Outlined.ContentCopy, null, tint = Palette.AccentText, modifier = Modifier.size(18.dp))
                    Text(stringResource(R.string.copy), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
                }
            }
        }
        Text(stringResource(R.string.secret_key_note), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        PrimaryButton(stringResource(R.string.saved_it), onDone, Modifier.fillMaxWidth())
    }
}

@Composable
private fun RestoreScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    var file by remember { mutableStateOf<ByteArray?>(null) }
    // From Drive: every vault in the account, newest first (file is the first one's).
    var vaults by remember { mutableStateOf<List<CloudSync.Found>>(emptyList()) }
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
        } else {
            file = null
            error = notBackup
        }
    }
    var driveToken by remember { mutableStateOf<String?>(null) }
    var finding by remember { mutableStateOf(false) }
    val noVault = stringResource(R.string.drive_no_vault)
    val signIn = GoogleAuth.rememberSignIn(
        onToken = { token ->
            finding = true
            scope.launch {
                try {
                    val found = withContext(Dispatchers.IO) { CloudSync.findVaults(token) }
                    val newest = found.firstOrNull()
                    if (newest == null) {
                        error = noVault
                    } else {
                        vaults = found
                        file = newest.snapshot
                        val synced = runCatching {
                            android.text.format.DateUtils.getRelativeTimeSpanString(
                                java.time.Instant.parse(newest.modified).toEpochMilli(), System.currentTimeMillis(), android.text.format.DateUtils.MINUTE_IN_MILLIS,
                            ).toString()
                        }.getOrDefault("")
                        fileName = if (found.size > 1) {
                            context.resources.getQuantityString(R.plurals.drive_found_many, found.size, found.size)
                        } else {
                            context.resources.getQuantityString(R.plurals.drive_found, newest.devices, newest.devices) +
                                if (synced.isEmpty()) "" else " · $synced"
                        }
                        driveToken = token
                        error = null
                    }
                } catch (failed: Exception) {
                    error = failed.message
                }
                finding = false
            }
        },
        onError = { message -> if (message != null) error = message },
    )
    val restore = restore@{
        val bytes = file ?: return@restore
        val key = normalizeSecretKey(secretKey)
        if (key == null) {
            error = badKey
            return@restore
        }
        busy = true
        scope.launch {
            try {
                val candidates = if (driveToken != null && vaults.isNotEmpty()) vaults.map { it.snapshot } else listOf(bytes)
                Session.work {
                    // The first vault these credentials open; wrong for all of them: the last error.
                    var failure: KeycoveException? = null
                    for (candidate in candidates) {
                        try {
                            joinFromBackup(candidate, password.toByteArray(), key)
                            failure = null
                            break
                        } catch (wrong: KeycoveException.WrongCredentials) {
                            failure = wrong
                        }
                    }
                    failure?.let { throw it }
                }
                Keys.saveSecretKey(key)
                driveToken?.let { CloudSync.joined(it) }
                Session.refresh()
            } catch (failed: KeycoveException) {
                error = failed.message
                busy = false
            }
        }
    }
    FormScreen(stringResource(R.string.restore_title), onBack) {
        Text(stringResource(R.string.restore_intro), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        Row(
            Modifier
                .fillMaxWidth()
                .clip(FieldShape)
                .background(Palette.Field)
                .border(1.dp, if (driveToken != null) Palette.Accent else Palette.Line, FieldShape)
                .clickable(enabled = !finding) { signIn() }
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(Icons.Outlined.CloudSync, null, tint = if (driveToken != null) Palette.AccentText else Palette.Dim)
            Column(Modifier.weight(1f)) {
                Text(
                    if (driveToken != null) fileName else stringResource(R.string.join_drive),
                    style = MaterialTheme.typography.titleSmall,
                )
                if (driveToken == null) Text(stringResource(R.string.join_drive_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
            if (finding) CircularProgressIndicator(Modifier.size(20.dp), color = Palette.AccentText, strokeWidth = 2.dp)
        }
        Row(
            Modifier
                .fillMaxWidth()
                .clip(FieldShape)
                .background(Palette.Field)
                .border(1.dp, if (file != null && driveToken == null) Palette.Accent else Palette.Line, FieldShape)
                .clickable { driveToken = null; vaults = emptyList(); pick.launch(arrayOf("*/*")) }
                .padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val fromFile = file != null && driveToken == null
            Icon(Icons.Outlined.Description, null, tint = if (fromFile) Palette.AccentText else Palette.Dim)
            Column(Modifier.weight(1f)) {
                Text(
                    if (fromFile) fileName else stringResource(R.string.choose_backup),
                    style = MaterialTheme.typography.titleSmall,
                )
                if (!fromFile) Text(stringResource(R.string.choose_backup_hint), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
        }
        KcField(password, { password = it; error = null }, stringResource(R.string.master_password), secret = true)
        KcField(
            secretKey, { secretKey = it; error = null }, stringResource(R.string.secret_key), mono = true,
            imeAction = ImeAction.Done, onDone = restore, error = error,
        )
        PrimaryButton(
            stringResource(R.string.restore), restore, Modifier.fillMaxWidth(),
            enabled = file != null && password.isNotEmpty() && secretKey.isNotBlank(), busy = busy,
        )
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
    val unlock = unlock@{
        if (password.isEmpty() || busy) return@unlock
        val key = Keys.secretKey()
        if (key == null) {
            error = noKey
            return@unlock
        }
        busy = true
        scope.launch {
            try {
                Session.work { uniffi.keycove_mobile.unlock(password.toByteArray(), key) }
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
            Logo(if (compact) 54 else 68)
            Spacer(Modifier.height(if (compact) 14.dp else 20.dp))
            Text(stringResource(R.string.welcome_back), style = MaterialTheme.typography.headlineSmall)
            Spacer(Modifier.height(6.dp))
            Text(subtitle ?: stringResource(R.string.unlock_hint), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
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
                        .clip(FieldShape)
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
                    color = Palette.Mute,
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
