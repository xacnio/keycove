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
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.sync.GoogleAuth
import dev.xacnio.keycove.ui.settings.Chevron
import dev.xacnio.keycove.ui.settings.Hue
import dev.xacnio.keycove.ui.settings.RowDivider
import dev.xacnio.keycove.ui.settings.SettingRow
import dev.xacnio.keycove.ui.settings.Spinner
import dev.xacnio.keycove.ui.settings.SwitchSettingRow
import kotlinx.coroutines.Dispatchers
import kotlin.math.roundToInt
import kotlinx.coroutines.withContext

/** Google Drive: connect, see when it last synced, sync now, disconnect. */
@Composable
fun DrivePanel(toast: (String) -> Unit) {
    val status by CloudSync.status.collectAsState()
    var connecting by remember { mutableStateOf(false) }
    val signIn = GoogleAuth.rememberSignIn(
        onToken = { token ->
            CloudSync.connected(token) { error ->
                connecting = false
                if (error != null) toast(error)
            }
        },
        onError = { message ->
            connecting = false
            if (message != null) toast(message)
        },
    )
    Panel {
        if (!status.connected) {
            SettingRow(
                stringResource(R.string.drive_connect),
                stringResource(R.string.drive_connect_text),
                Icons.Outlined.CloudSync,
                Hue.Sync,
                enabled = !connecting,
                onClick = {
                    connecting = true
                    signIn()
                },
            ) { if (connecting) Spinner() else Chevron() }
            return@Panel
        }
        val problem = status.error != null && !status.busy
        val line = when {
            status.busy -> stringResource(R.string.drive_syncing)
            status.error != null -> status.error!!
            status.lastSync > 0 -> stringResource(R.string.drive_last_sync, relativeTime(status.lastSync))
            else -> stringResource(R.string.drive_never)
        }
        SettingRow(
            stringResource(R.string.google_drive),
            status.email.ifEmpty { null },
            Icons.Outlined.CloudDone,
            if (problem) Palette.Warn else Palette.Success,
            detail = line,
            detailColor = if (problem) Palette.Warn else Palette.Mute,
        )
        RowDivider()
        val again = status.needsSignIn
        SettingRow(
            stringResource(if (again) R.string.drive_allow_again else R.string.drive_sync_now),
            icon = if (again) Icons.Outlined.Key else Icons.Outlined.Sync,
            tint = Palette.AccentText,
            enabled = !status.busy,
            onClick = { if (again) signIn() else CloudSync.now() },
        ) { if (status.busy) Spinner() }
        RowDivider()
        SettingRow(
            stringResource(R.string.drive_disconnect),
            stringResource(R.string.settings_drive_disconnect_text),
            Icons.Outlined.LinkOff,
            Palette.Danger,
            titleColor = Palette.Danger,
            onClick = { CloudSync.disconnect() },
        )
    }
}

/** One line for the settings home: where the vault syncs and when it last did. */
@Composable
fun syncSummary(): String {
    val status by CloudSync.status.collectAsState()
    return when {
        !status.connected -> stringResource(R.string.settings_sum_drive_off)
        status.busy -> stringResource(R.string.settings_sum_drive_syncing)
        status.error != null -> stringResource(R.string.settings_sum_drive_problem)
        status.lastSync > 0 -> stringResource(R.string.settings_sum_drive_synced, relativeTime(status.lastSync))
        else -> stringResource(R.string.settings_sum_drive_never)
    }
}

private fun relativeTime(time: Long): String =
    DateUtils.getRelativeTimeSpanString(time, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString()

/** The accent colours, the desktop's, with the chosen one named under them. */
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
                            .border(2.dp, if (selected) Color.White else Color.Transparent, CircleShape)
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

/** The home screen icon: the desktop's drawings, the chosen one named under them. */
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
                    Image(
                        painterResource(icon.preview),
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

/** The backgrounds: colour clouds, the pictures that come with Keycove, or one of the person's own. */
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
        // A picture can be blurred and darkened, as on the desktop; the clouds have neither.
        if (Look.wallpaper !is Look.Wallpaper.Clouds) {
            RowDivider()
            LevelRow(stringResource(R.string.picture_blur), choice.blur) { value, done -> Look.setPictureLook(value, Look.choice.dim, done) }
            LevelRow(stringResource(R.string.picture_dim), choice.dim) { value, done -> Look.setPictureLook(Look.choice.blur, value, done) }
        }
    }
}

/** A 0–100 % slider; the background follows it as it moves, and it syncs once let go. */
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
            // The desktop's slider: a white knob with an accent dot on a thin track.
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

/** Whether the look goes to the vault's other devices. */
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

/** "Indigo · Aurora": the accent and the background, for the settings home. */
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

@Composable
private fun PicturePreview(wallpaper: Look.Wallpaper) {
    val version = Look.pictureVersion
    val picture by produceState<ImageBitmap?>(null, wallpaper, version) {
        value = withContext(Dispatchers.IO) { Look.loadBitmap(wallpaper, 360)?.asImageBitmap() }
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
