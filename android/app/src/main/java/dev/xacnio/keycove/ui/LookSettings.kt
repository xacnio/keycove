// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import android.net.Uri
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.draw.shadow
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AddPhotoAlternate
import androidx.compose.material.icons.outlined.BrightnessAuto
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.LightMode
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material.icons.outlined.SwitchAccount
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.AppIcons
import dev.xacnio.keycove.Look
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import dev.xacnio.keycove.R
import dev.xacnio.keycove.sync.Account
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.sync.GoogleAuth
import dev.xacnio.keycove.sync.Provider
import dev.xacnio.keycove.ui.settings.Chevron
import dev.xacnio.keycove.ui.settings.Hue
import dev.xacnio.keycove.ui.settings.Note
import dev.xacnio.keycove.ui.settings.RowDivider
import dev.xacnio.keycove.ui.settings.SettingRow
import dev.xacnio.keycove.ui.settings.Spinner
import dev.xacnio.keycove.ui.settings.SwitchSettingRow
import kotlinx.coroutines.Dispatchers
import kotlin.math.roundToInt
import kotlinx.coroutines.withContext

/** One provider at a time: switching asks first. */
@Composable
fun SyncPanel(toast: (String) -> Unit) {
    val context = LocalContext.current
    val status by CloudSync.status.collectAsState()
    val progress by CloudSync.progress.collectAsState()
    var connecting by remember { mutableStateOf<Provider?>(null) }
    var switching by remember { mutableStateOf<Provider?>(null) }
    var otherAccount by remember { mutableStateOf<Account?>(null) }
    var cancelApple by remember { mutableStateOf<(() -> Unit)?>(null) }
    DisposableEffect(Unit) {
        onDispose { cancelApple?.invoke() }
    }
    val done: (String?) -> Unit = { error ->
        connecting = null
        if (error != null) toast(error)
    }
    val googleSignIn = GoogleAuth.rememberSignIn(
        onToken = { token -> CloudSync.connectGoogle(token, done) },
        onError = { message -> done(message) },
    )
    // [pick]: let the user choose the Google account.
    fun signIn(provider: Provider, pick: Boolean = true) {
        connecting = provider
        if (provider == Provider.Google) {
            googleSignIn(pick)
            return
        }
        cancelApple = CloudSync.signInApple(
            context,
            onSignedIn = { account ->
                cancelApple = null
                if (CloudSync.doubtAbout(account) != null) otherAccount = account else CloudSync.connect(account, done)
            },
            onError = { message ->
                cancelApple = null
                done(message)
            },
        )
    }

    // Only Apple's browser wait can be cancelled; Google's sheet can't.
    fun stopApple() {
        cancelApple?.invoke()
        cancelApple = null
        connecting = null
    }

    fun canTap(provider: Provider) = connecting == null || (connecting == provider && provider == Provider.ICloud)

    fun tap(provider: Provider) {
        when {
            connecting == provider -> stopApple()
            status.connected -> switching = provider
            else -> signIn(provider)
        }
    }

    val current = status.provider
    if (current == null) {
        Panel {
            ConnectRow(Provider.Google, connecting == Provider.Google, canTap(Provider.Google)) { tap(Provider.Google) }
            RowDivider()
            ConnectRow(Provider.ICloud, connecting == Provider.ICloud, canTap(Provider.ICloud)) { tap(Provider.ICloud) }
        }
        Note(stringResource(R.string.cloud_choose_text))
    } else {
        val name = stringResource(current.label)
        val problem = status.error != null && !status.busy
        val moving = progress
        val line = when {
            moving != null -> moving.text
            status.busy -> stringResource(R.string.drive_syncing)
            status.error != null -> status.error!!
            status.lastSync > 0 -> stringResource(R.string.drive_last_sync, relativeTime(status.lastSync))
            else -> stringResource(R.string.drive_never)
        }
        Panel {
            SettingRow(
                name,
                status.account.ifEmpty { null },
                Icons.Outlined.CloudDone,
                if (problem) Palette.Warn else Palette.Success,
                detail = line,
                detailColor = if (problem) Palette.Warn else Palette.Mute,
            )
            if (moving != null) {
                Column(
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    LinearProgressIndicator(
                        progress = { moving.fraction.coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth(),
                        color = Palette.Accent,
                        trackColor = Palette.Line,
                    )
                    Text(moving.detail, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                }
            }
            RowDivider()
            val again = status.needsSignIn
            val waiting = connecting == current
            SettingRow(
                stringResource(
                    when {
                        !again -> R.string.drive_sync_now
                        current == Provider.ICloud -> R.string.icloud_sign_in_again
                        else -> R.string.drive_allow_again
                    },
                ),
                if (waiting && current == Provider.ICloud) stringResource(R.string.icloud_waiting_browser) else null,
                icon = if (again) Icons.Outlined.Key else Icons.Outlined.Sync,
                tint = Palette.AccentText,
                enabled = !status.busy && canTap(current),
                onClick = {
                    when {
                        waiting -> stopApple()
                        again -> signIn(current, pick = false)
                        else -> CloudSync.now()
                    }
                },
            ) { if (status.busy || waiting) Spinner() }
            if (current == Provider.Google) {
                RowDivider()
                SettingRow(
                    stringResource(R.string.drive_change_account),
                    stringResource(R.string.drive_change_account_text),
                    icon = Icons.Outlined.SwitchAccount,
                    tint = Palette.AccentText,
                    enabled = !status.busy && connecting == null,
                    onClick = { signIn(Provider.Google) },
                ) { if (connecting == Provider.Google) Spinner() else Chevron() }
            }
            RowDivider()
            SettingRow(
                stringResource(R.string.drive_disconnect),
                stringResource(R.string.cloud_disconnect_text, name),
                Icons.Outlined.LinkOff,
                Palette.Danger,
                titleColor = Palette.Danger,
                onClick = { CloudSync.disconnect() },
            )
        }
        Spacer(Modifier.height(12.dp))
        val other = if (current == Provider.Google) Provider.ICloud else Provider.Google
        Panel {
            ConnectRow(other, connecting == other, canTap(other)) { tap(other) }
        }
    }

    otherAccount?.let { account ->
        val first = CloudSync.doubtAbout(account) == CloudSync.AccountDoubt.First
        val name = stringResource(account.provider.label)
        val refuse = {
            otherAccount = null
            connecting = null
        }
        AlertDialog(
            onDismissRequest = refuse,
            containerColor = Palette.Surface,
            title = { Text(stringResource(if (first) R.string.cloud_first_account_q else R.string.cloud_other_account_q, name)) },
            text = { Text(stringResource(if (first) R.string.cloud_first_account_text else R.string.cloud_other_account_text, name)) },
            confirmButton = {
                QuietButton(stringResource(if (first) R.string.cloud_first_account_use else R.string.cloud_other_account_use), {
                    otherAccount = null
                    CloudSync.connect(account, done)
                })
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), refuse, color = Palette.Dim) },
        )
    }

    switching?.let { target ->
        AlertDialog(
            onDismissRequest = { switching = null },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.cloud_switch_q, stringResource(target.label))) },
            text = { Text(stringResource(R.string.cloud_switch_text, stringResource(current?.label ?: target.label))) },
            confirmButton = {
                QuietButton(stringResource(R.string.cloud_switch), {
                    switching = null
                    signIn(target)
                })
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { switching = null }, color = Palette.Dim) },
        )
    }
}

@Composable
private fun ConnectRow(provider: Provider, waiting: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val apple = provider == Provider.ICloud
    val available = !apple || CloudSync.icloudAvailable
    SettingRow(
        stringResource(if (apple) R.string.icloud_connect else R.string.drive_connect),
        when {
            !available -> stringResource(R.string.icloud_unavailable)
            apple && waiting -> stringResource(R.string.icloud_waiting_browser)
            apple -> stringResource(R.string.icloud_connect_web_text)
            else -> stringResource(R.string.drive_connect_text)
        },
        if (apple) Icons.Outlined.Cloud else Icons.Outlined.CloudSync,
        Hue.Sync,
        enabled = available && enabled,
        onClick = onClick,
    ) { if (waiting) Spinner() else Chevron() }
}

@Composable
fun syncSummary(): String {
    val status by CloudSync.status.collectAsState()
    val progress by CloudSync.progress.collectAsState()
    val name = status.provider?.let { stringResource(it.label) }
    val moving = progress
    return when {
        name == null -> stringResource(R.string.cloud_sum_off)
        moving != null -> moving.text
        status.busy -> stringResource(R.string.cloud_sum_syncing, name)
        status.error != null -> stringResource(R.string.cloud_sum_problem, name)
        status.lastSync > 0 -> stringResource(R.string.cloud_sum_synced, name, relativeTime(status.lastSync))
        else -> stringResource(R.string.cloud_sum_never, name)
    }
}

private fun relativeTime(time: Long): String =
    DateUtils.getRelativeTimeSpanString(time, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString()

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AccentPanel() {
    val choice = Look.choice
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                for ((id, rgb) in Look.ACCENTS) {
                    val selected = id == choice.accent
                    Box(
                        Modifier
                            .size(38.dp)
                            .clip(CircleShape)
                            .background(Color((0xFF shl 24) or rgb))
                            .border(2.dp, if (selected) Palette.Text else Color.Transparent, CircleShape)
                            .clickable { Look.setAccent(id) },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (selected) Icon(Icons.Outlined.Check, null, tint = Color.White, modifier = Modifier.size(18.dp))
                    }
                }
            }
            Text(accentLabel(choice.accent), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
fun ThemePanel() {
    val current = Look.theme
    Panel {
        Row(Modifier.fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (id in Look.THEMES) {
                val selected = id == current
                val (icon: ImageVector, label: String) = when (id) {
                    "light" -> Icons.Outlined.LightMode to stringResource(R.string.theme_light)
                    "system" -> Icons.Outlined.BrightnessAuto to stringResource(R.string.theme_system)
                    else -> Icons.Outlined.DarkMode to stringResource(R.string.theme_dark)
                }
                Column(
                    Modifier
                        .weight(1f)
                        .clip(FieldShape)
                        .background(if (selected) Palette.Accent.copy(alpha = 0.16f) else Palette.ink(0.04f))
                        .border(1.dp, if (selected) Palette.Accent else Palette.Line, FieldShape)
                        .clickable { Look.chooseTheme(id) }
                        .padding(vertical = 14.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(icon, null, tint = if (selected) Palette.AccentText else Palette.Dim, modifier = Modifier.size(22.dp))
                    Text(
                        label,
                        color = if (selected) Palette.Text else Palette.Dim,
                        style = MaterialTheme.typography.labelLarge,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AppIconPanel() {
    val context = LocalContext.current
    var current by remember { mutableStateOf(AppIcons.current(context)) }
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for (icon in AppIcons.ALL) {
                    val selected = icon.id == current.id
                    IconPreview(
                        icon.preview,
                        contentDescription = stringResource(icon.label),
                        modifier = Modifier
                            .size(52.dp)
                            .border(2.dp, if (selected) Look.accent else Color.Transparent, RoundedCornerShape(15.dp))
                            .padding(4.dp)
                            .clip(RoundedCornerShape(11.dp))
                            .clickable {
                                if (!selected) {
                                    AppIcons.set(context, icon.id)
                                    current = icon
                                }
                            },
                    )
                }
            }
            Text(stringResource(current.label), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            Text(stringResource(R.string.app_icon_note), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BackgroundPanel(toast: (String) -> Unit) {
    val choice = Look.choice
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        if (uri != null) Look.choosePicture(uri)?.let(toast)
    }
    Panel {
        FlowRow(
            Modifier.padding(16.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            for (backdrop in Look.BACKDROPS) {
                WallpaperTile(backdropLabel(backdrop), backdrop == choice.wallpaper, onClick = { Look.setWallpaper(backdrop) }) {
                    CloudsPreview(backdrop)
                }
            }
            for (photo in Look.PHOTOS) {
                val id = "photo:$photo"
                WallpaperTile(photoLabel(photo), id == choice.wallpaper, onClick = { Look.setWallpaper(id) }) {
                    PicturePreview(Look.Wallpaper.Photo(photo))
                }
            }
            val custom = Look.wallpaper as? Look.Wallpaper.Custom
            WallpaperTile(stringResource(R.string.your_picture), custom != null, onClick = {
                pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            }) {
                if (custom != null) {
                    PicturePreview(custom)
                } else {
                    Box(Modifier.fillMaxSize().background(Palette.Raised), contentAlignment = Alignment.Center) {
                        Icon(Icons.Outlined.AddPhotoAlternate, null, tint = Palette.Dim)
                    }
                }
            }
        }
        // Clouds have no blur or dim.
        if (Look.wallpaper !is Look.Wallpaper.Clouds) {
            RowDivider()
            LevelRow(stringResource(R.string.picture_blur), choice.blur) { value, done -> Look.setPictureLook(value, Look.choice.dim, done) }
            LevelRow(stringResource(if (Palette.light) R.string.picture_lighten else R.string.picture_dim), choice.dim) { value, done -> Look.setPictureLook(Look.choice.blur, value, done) }
        }
    }
}

/** The background follows live; syncs on release. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun LevelRow(label: String, value: Int, onChange: (Int, Boolean) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
            Text("$value%", color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        }
        androidx.compose.material3.Slider(
            value = value.toFloat(),
            onValueChange = { onChange(it.roundToInt(), false) },
            onValueChangeFinished = { onChange(value, true) },
            valueRange = 0f..100f,
            // Matches the desktop slider.
            thumb = {
                Box(
                    Modifier.size(22.dp).shadow(4.dp, CircleShape).background(Color.White, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Box(Modifier.size(9.dp).background(Palette.Accent, CircleShape)) }
            },
            track = { state ->
                androidx.compose.material3.SliderDefaults.Track(
                    sliderState = state,
                    modifier = Modifier.height(6.dp),
                    colors = androidx.compose.material3.SliderDefaults.colors(
                        activeTrackColor = Palette.Accent,
                        inactiveTrackColor = Palette.Raised,
                    ),
                    drawStopIndicator = null,
                    thumbTrackGapSize = 0.dp,
                )
            },
        )
    }
}

@Composable
fun LookSyncPanel() {
    var sync by remember { mutableStateOf(Look.sync) }
    Panel {
        SwitchSettingRow(stringResource(R.string.look_sync), sync, Icons.Outlined.Devices, Hue.Sync, stringResource(R.string.look_sync_text)) {
            sync = it
            Look.sync = it
        }
    }
}

/** e.g. "Indigo · Aurora". */
@Composable
fun lookSummary(): String {
    val choice = Look.choice
    val background = when (val wallpaper = Look.wallpaperOf(choice.wallpaper)) {
        is Look.Wallpaper.Clouds -> backdropLabel(wallpaper.backdrop)
        is Look.Wallpaper.Photo -> photoLabel(wallpaper.id)
        is Look.Wallpaper.Custom -> stringResource(R.string.your_picture)
    }
    return "${accentLabel(choice.accent)} · $background"
}

@Composable
private fun accentLabel(id: String): String = stringResource(
    when (id) {
        "blue" -> R.string.accent_blue
        "cyan" -> R.string.accent_cyan
        "green" -> R.string.accent_green
        "amber" -> R.string.accent_amber
        "orange" -> R.string.accent_orange
        "pink" -> R.string.accent_pink
        "red" -> R.string.accent_red
        else -> R.string.accent_indigo
    },
)

@Composable
private fun WallpaperTile(label: String, selected: Boolean, onClick: () -> Unit, preview: @Composable () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Column(Modifier.width(92.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier
                .fillMaxWidth()
                .aspectRatio(0.72f)
                .clip(shape)
                .border(2.dp, if (selected) Palette.Accent else Palette.Line, shape)
                .clickable(onClick = onClick),
        ) { preview() }
        Text(
            label,
            color = if (selected) Palette.Text else Palette.Dim,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun CloudsPreview(backdrop: String) {
    val glow = Look.glow
    val clouds = Look.clouds(backdrop)
    Box(
        Modifier.fillMaxSize().background(Palette.Background).drawBehind {
            drawRect(Brush.linearGradient(listOf(glow, Palette.Background), start = Offset.Zero, end = Offset(size.width * 0.55f, size.height * 0.55f)))
            val longer = maxOf(size.width, size.height)
            for (cloud in clouds) {
                drawRect(
                    Brush.radialGradient(
                        0f to cloud.color.copy(alpha = cloud.strength),
                        0.45f to cloud.color.copy(alpha = cloud.strength * 0.45f),
                        1f to Color.Transparent,
                        center = Offset(size.width * cloud.x, size.height * cloud.y),
                        radius = cloud.radius * longer,
                    ),
                )
            }
        },
    )
}

/** Kept for the process so the page opens instantly next time. */
private object Previews {
    private val pictures = android.util.LruCache<String, ImageBitmap>(16)

    fun cached(key: String): ImageBitmap? = pictures.get(key)

    suspend fun load(key: String, decode: () -> ImageBitmap?): ImageBitmap? =
        pictures.get(key) ?: withContext(Dispatchers.IO) { decode() }?.also { pictures.put(key, it) }
}

/** Decoded off the main thread; blank meanwhile. */
@Composable
private fun IconPreview(@androidx.annotation.DrawableRes id: Int, contentDescription: String, modifier: Modifier) {
    val context = LocalContext.current
    val key = "res:$id"
    val picture by produceState(Previews.cached(key), id) {
        value = Previews.load(key) { android.graphics.BitmapFactory.decodeResource(context.resources, id)?.asImageBitmap() }
    }
    Box(modifier) {
        picture?.let { Image(it, contentDescription, Modifier.fillMaxSize()) }
    }
}

@Composable
private fun PicturePreview(wallpaper: Look.Wallpaper) {
    val version = Look.pictureVersion
    val key = when (wallpaper) {
        is Look.Wallpaper.Photo -> "photo:${wallpaper.id}:${Palette.light}"
        is Look.Wallpaper.Custom -> "custom:${wallpaper.name}:$version"
        is Look.Wallpaper.Clouds -> "clouds"
    }
    val picture by produceState(Previews.cached(key), key) {
        value = Previews.load(key) { Look.loadBitmap(wallpaper, 360)?.asImageBitmap() }
    }
    Box(Modifier.fillMaxSize().background(Palette.Raised)) {
        picture?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
}

@Composable
private fun backdropLabel(id: String): String = stringResource(
    when (id) {
        "ocean" -> R.string.bg_ocean
        "sunset" -> R.string.bg_sunset
        "forest" -> R.string.bg_forest
        "plain" -> R.string.bg_plain
        "violet" -> R.string.bg_violet
        else -> R.string.bg_aurora
    },
)

@Composable
private fun photoLabel(id: String): String = stringResource(
    when (id) {
        "ocean" -> R.string.photo_ocean
        "dusk" -> R.string.photo_dusk
        "aurora" -> R.string.photo_aurora
        else -> R.string.photo_nebula
    },
)
