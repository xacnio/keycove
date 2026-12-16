package dev.xacnio.keycove.ui.item

import android.content.Context
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Backdrop
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.FileInfo
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.addFileItem
import uniffi.keycove_mobile.attachFile
import uniffi.keycove_mobile.maxFileSize
import uniffi.keycove_mobile.readFile
import uniffi.keycove_mobile.removeFile

/**
 * "New file": the system's picker opens at once; each picked file becomes a file item. [onDone]
 * gets the last one made, or null when nothing was picked.
 */
@Composable
fun NewFilesScreen(onDone: (String?) -> Unit) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var started by rememberSaveable { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) {
            onDone(null)
            return@rememberLauncherForActivityResult
        }
        scope.launch {
            var last: String? = null
            var added = 0
            var failed: String? = null
            for (uri in uris) {
                val name = displayName(context, uri)
                try {
                    last = Session.work {
                        val bytes = readPicked(context, uri)
                        try {
                            addFileItem(name, bytes)
                        } finally {
                            bytes.fill(0)
                        }
                    }
                    added++
                } catch (error: Exception) {
                    failed = "$name: ${error.message.orEmpty()}"
                }
            }
            Session.reload()
            when {
                failed != null -> toast(failed)
                added > 1 -> toast(context.resources.getQuantityString(R.plurals.itm_files_added, added, added))
            }
            onDone(last)
        }
    }
    LaunchedEffect(Unit) {
        if (!started) {
            started = true
            picker.launch(arrayOf("*/*"))
        }
    }
    Backdrop { Box(Modifier.fillMaxSize()) }
}

/** A picked file's bytes, refused before reading when it is too large. */
private fun readPicked(context: Context, uri: Uri): ByteArray {
    val size = fileSize(context, uri)
    if (size != null && size > maxFileSize().toLong()) {
        throw IllegalArgumentException(context.getString(R.string.itm_attachment_too_large))
    }
    return context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw IllegalStateException(context.getString(R.string.itm_file_unreadable))
}

/** Adding, saving and removing an item's files, through the system's document pickers. */
internal class FileActions(val add: () -> Unit, val save: (FileInfo) -> Unit, val remove: (FileInfo) -> Unit)

@Composable
internal fun rememberFileActions(id: String, onChanged: () -> Unit): FileActions {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        scope.launch {
            var added = 0
            var failed: String? = null
            for (uri in uris) {
                val name = displayName(context, uri)
                try {
                    Session.work {
                        val bytes = readPicked(context, uri)
                        try {
                            attachFile(id, name, bytes)
                        } finally {
                            bytes.fill(0)
                        }
                    }
                    added++
                } catch (error: KeycoveException) {
                    failed = "$name: ${error.message.orEmpty()}"
                } catch (error: Exception) {
                    failed = "$name: ${error.message.orEmpty()}"
                }
            }
            Session.reload()
            onChanged()
            when {
                failed != null -> toast(failed)
                added > 0 -> toast(context.resources.getQuantityString(R.plurals.itm_files_added, added, added))
            }
        }
    }
    var pending by remember { mutableStateOf<FileInfo?>(null) }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val file = pending
        pending = null
        if (uri == null || file == null) return@rememberLauncherForActivityResult
        scope.launch {
            try {
                Session.work {
                    val bytes = readFile(id, file.id)
                    try {
                        context.contentResolver.openOutputStream(uri, "wt")?.use { it.write(bytes) }
                    } finally {
                        bytes.fill(0)
                    }
                }
                toast(context.getString(R.string.itm_saved_file))
            } catch (error: Exception) {
                toast(context.getString(R.string.itm_save_failed, error.message.orEmpty()))
            }
        }
    }
    return remember(id, picker, saver) {
        FileActions(
            add = { picker.launch(arrayOf("*/*")) },
            save = { file ->
                pending = file
                saver.launch(file.name)
            },
            remove = { file ->
                scope.launch {
                    try {
                        Session.work { removeFile(id, file.id) }
                        Session.reload()
                        onChanged()
                        toast(context.getString(R.string.itm_file_removed))
                    } catch (error: KeycoveException) {
                        toast(error.message.orEmpty())
                    }
                }
            },
        )
    }
}

/** The item's files, each to save or remove, and a row that adds more. */
@Composable
internal fun FilesPanel(files: List<FileInfo>, trashed: Boolean, actions: FileActions, previewOf: String? = null) {
    var removing by remember { mutableStateOf<FileInfo?>(null) }
    // A file item's first picture, shown above its files.
    val picture = files.firstOrNull { isImage(it.name) }.takeIf { previewOf != null }
    var preview by remember(picture?.id) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(picture?.id) {
        if (picture == null || previewOf == null) return@LaunchedEffect
        preview = runCatching {
            Session.work {
                val bytes = readFile(previewOf, picture.id)
                try {
                    decodePreview(bytes)
                } finally {
                    bytes.fill(0)
                }
            }
        }.getOrNull()
    }
    Panel {
        preview?.let { bitmap ->
            Image(
                bitmap,
                contentDescription = picture?.name,
                contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxWidth().heightIn(max = 360.dp).padding(12.dp).clip(RoundedCornerShape(8.dp)),
            )
            HorizontalDivider(color = Palette.Line, thickness = 1.dp)
        }
        files.forEachIndexed { index, file ->
            if (index > 0) HorizontalDivider(color = Palette.Line, thickness = 1.dp)
            FileRow(file, trashed, onSave = { actions.save(file) }, onRemove = { removing = file })
        }
        if (!trashed) {
            HorizontalDivider(color = Palette.Line, thickness = 1.dp)
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(onClick = actions.add)
                    .heightIn(min = 52.dp)
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(Icons.Outlined.Add, null, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
                Text(stringResource(R.string.itm_add_file), color = Palette.AccentText, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
    val file = removing
    if (file != null) {
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text(stringResource(R.string.itm_remove_file_q)) },
            text = { Text(stringResource(R.string.itm_remove_file_text, file.name)) },
            confirmButton = {
                QuietButton(stringResource(R.string.itm_remove_file), {
                    removing = null
                    actions.remove(file)
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { removing = null }, color = Palette.Dim) },
            containerColor = Palette.Surface,
        )
    }
}

@Composable
private fun FileRow(file: FileInfo, trashed: Boolean, onSave: () -> Unit, onRemove: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onSave)
            .heightIn(min = 60.dp)
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(36.dp).clip(RoundedCornerShape(9.dp)).background(Palette.Line),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (isImage(file.name)) Icons.Outlined.Image else Icons.Outlined.InsertDriveFile,
                null,
                tint = Palette.Dim,
                modifier = Modifier.size(20.dp),
            )
        }
        Column(Modifier.weight(1f)) {
            Text(file.name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val about = if (file.addedAt > 0) "${sizeText(file.size.toLong())} · ${relativeTime(file.addedAt)}" else sizeText(file.size.toLong())
            Text(about, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        }
        IconButton(onClick = onSave) { Icon(Icons.Outlined.Download, stringResource(R.string.itm_save_file), tint = Palette.AccentText) }
        if (!trashed) {
            IconButton(onClick = onRemove) { Icon(Icons.Outlined.Delete, stringResource(R.string.itm_remove_file), tint = Palette.Dim) }
        }
    }
}

/** A picture scaled down to about 1600 px on its long side, so a large photo stays light. */
private fun decodePreview(bytes: ByteArray): ImageBitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= 1600) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

private fun isImage(name: String): Boolean {
    val lower = name.lowercase()
    return listOf(".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".heic", ".tif", ".tiff").any { lower.endsWith(it) }
}

/** 512 B, 12,3 KB, 4,1 MB. */
internal fun sizeText(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> String.format(java.util.Locale.ROOT, "%.1f KB", bytes / 1024.0).replace('.', ',')
    else -> String.format(java.util.Locale.ROOT, "%.1f MB", bytes / (1024.0 * 1024.0)).replace('.', ',')
}

private fun displayName(context: Context, uri: Uri): String {
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) {
            val name = cursor.getString(0)
            if (!name.isNullOrBlank()) return name
        }
    }
    return uri.lastPathSegment?.substringAfterLast('/') ?: "file"
}

private fun fileSize(context: Context, uri: Uri): Long? {
    context.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst() && !cursor.isNull(0)) return cursor.getLong(0)
    }
    return null
}
