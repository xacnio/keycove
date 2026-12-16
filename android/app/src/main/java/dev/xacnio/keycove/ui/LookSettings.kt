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
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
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
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.R
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.sync.GoogleAuth
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Google Drive: connect, see when it last synced, sync now, disconnect. */
@Composable
fun SyncSection(toast: (String) -> Unit) {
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
    SectionLabel(stringResource(R.string.section_sync))
    Panel {
        if (!status.connected) {
            Row(
                Modifier.fillMaxWidth().clickable(enabled = !connecting) {
                    connecting = true
                    signIn()
                }.padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Icon(Icons.Outlined.CloudSync, null, tint = Palette.AccentText)
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.drive_connect), style = MaterialTheme.typography.titleSmall)
                    Text(stringResource(R.string.drive_connect_text), color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
                }
                if (connecting) CircularProgressIndicator(Modifier.size(20.dp), color = Palette.AccentText, strokeWidth = 2.dp)
            }
            return@Panel
        }
        Row(
            Modifier.fillMaxWidth().padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Icon(Icons.Outlined.CloudSync, null, tint = if (status.error != null) Palette.Warn else Palette.Success)
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.google_drive), style = MaterialTheme.typography.titleSmall)
                if (status.email.isNotEmpty()) {
                    Text(status.email, color = Palette.Dim, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                val line = when {
                    status.busy -> stringResource(R.string.drive_syncing)
                    status.error != null -> status.error!!
                    status.lastSync > 0 -> stringResource(
                        R.string.drive_last_sync,
                        DateUtils.getRelativeTimeSpanString(status.lastSync, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString(),
                    )
                    else -> stringResource(R.string.drive_never)
                }
                Text(line, color = if (status.error != null && !status.busy) Palette.Warn else Palette.Mute, style = MaterialTheme.typography.bodySmall)
            }
            if (status.busy) CircularProgressIndicator(Modifier.size(20.dp), color = Palette.AccentText, strokeWidth = 2.dp)
        }
        HorizontalDivider(color = Palette.Line)
        Row(Modifier.fillMaxWidth()) {
            val again = status.needsSignIn
            Text(
                stringResource(if (again) R.string.drive_allow_again else R.string.drive_sync_now),
                color = Palette.AccentText,
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.weight(1f).clickable(enabled = !status.busy) {
                    if (again) signIn() else CloudSync.now()
                }.padding(16.dp),
            )
            Text(
                stringResource(R.string.drive_disconnect),
                color = Palette.Danger,
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.clickable { CloudSync.disconnect() }.padding(16.dp),
            )
        }
    }
}

/** The accent and the background, the same choices as on the desktop, and whether they sync. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AppearanceSection(toast: (String) -> Unit) {
    val choice = Look.choice
    var sync by remember { mutableStateOf(Look.sync) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        if (uri != null) Look.choosePicture(uri)?.let(toast)
    }
    SectionLabel(stringResource(R.string.section_appearance))
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.accent_colour), style = MaterialTheme.typography.titleSmall)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for ((id, rgb) in Look.ACCENTS) {
                    val selected = id == choice.accent
                    Box(
                        Modifier
                            .size(34.dp)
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
            Text(stringResource(R.string.background), style = MaterialTheme.typography.titleSmall, modifier = Modifier.padding(top = 4.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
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
        }
        HorizontalDivider(color = Palette.Line)
        Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            SwitchRow(stringResource(R.string.look_sync), sync, stringResource(R.string.look_sync_text)) {
                sync = it
                Look.sync = it
            }
        }
    }
}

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
