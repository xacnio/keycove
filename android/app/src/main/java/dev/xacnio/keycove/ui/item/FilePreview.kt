package dev.xacnio.keycove.ui.item

import android.graphics.BitmapFactory
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.QuietButton
import dev.xacnio.keycove.ui.rememberToast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.FileInfo
import uniffi.keycove_mobile.PdfChar
import uniffi.keycove_mobile.PdfDocument
import uniffi.keycove_mobile.readFile

/** Text beyond this is cut, so a large log stays quick to show. */
private const val MAX_TEXT = 256 * 1024

/** What a file shows as, once read. */
private sealed interface Shown {
    data object Loading : Shown
    class Picture(val bitmap: ImageBitmap) : Shown
    class Text(val text: String, val cut: Boolean) : Shown
    class Pdf(val document: PdfDocument) : Shown
    class Unsupported(val reason: Int) : Shown
}

/**
 * A file's contents inside the item: a picture, text that can be selected and copied, or a PDF's
 * pages with selectable text. Read from the vault into memory only; nothing is written out.
 */
@Composable
internal fun FilePreview(itemId: String, file: FileInfo) {
    var shown by remember(file.id) { mutableStateOf<Shown>(Shown.Loading) }
    LaunchedEffect(file.id) {
        shown = runCatching {
            Session.work {
                val bytes = readFile(itemId, file.id)
                try {
                    open(file.name, bytes)
                } finally {
                    bytes.fill(0)
                }
            }
        }.getOrElse { Shown.Unsupported(R.string.itm_file_unreadable) }
    }
    val current = shown
    DisposableEffect(current) {
        onDispose { (current as? Shown.Pdf)?.document?.close() }
    }
    when (current) {
        Shown.Loading -> Note(stringResource(R.string.itm_preview_opening))
        is Shown.Picture -> Image(
            current.bitmap,
            contentDescription = file.name,
            contentScale = ContentScale.Fit,
            modifier = Modifier.fillMaxWidth().heightIn(max = 420.dp).padding(12.dp).clip(RoundedCornerShape(8.dp)),
        )
        is Shown.Text -> Column(Modifier.fillMaxWidth().padding(12.dp)) {
            SelectionContainer {
                Text(
                    current.text,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.5.sp,
                    lineHeight = 19.sp,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .background(Palette.Line.copy(alpha = 0.35f))
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                )
            }
            if (current.cut) {
                Text(stringResource(R.string.itm_text_cut), color = Palette.Mute, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(top = 8.dp))
            }
        }
        is Shown.Pdf -> PdfPages(current.document)
        is Shown.Unsupported -> Note(stringResource(current.reason))
    }
}

@Composable
private fun Note(text: String) {
    Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(16.dp))
}

/** Reads a file into what it shows as; runs off the main thread. */
private fun open(name: String, bytes: ByteArray): Shown {
    val lower = name.lowercase()
    val ext = lower.substringAfterLast('.', "")
    return when {
        ext in setOf("mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3", "wav", "m4a", "ogg", "flac") -> Shown.Unsupported(R.string.itm_preview_media)
        ext == "pdf" || bytes.startsWith("%PDF".toByteArray()) ->
            runCatching { Shown.Pdf(PdfDocument(bytes)) }.getOrElse { Shown.Unsupported(R.string.itm_pdf_unreadable) }
        ext in setOf("png", "jpg", "jpeg", "gif", "webp", "bmp", "heic") || isPictureBytes(bytes) ->
            decodePicture(bytes)?.let { Shown.Picture(it) } ?: Shown.Unsupported(R.string.itm_preview_unsupported)
        isText(bytes) -> {
            val cut = bytes.size > MAX_TEXT
            Shown.Text(String(bytes, 0, minOf(bytes.size, MAX_TEXT), Charsets.UTF_8), cut)
        }
        else -> Shown.Unsupported(R.string.itm_preview_unsupported)
    }
}

private fun ByteArray.startsWith(prefix: ByteArray): Boolean =
    size >= prefix.size && prefix.indices.all { this[it] == prefix[it] }

private fun isPictureBytes(bytes: ByteArray): Boolean =
    bytes.startsWith(byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte())) ||
        bytes.startsWith(byteArrayOf(0xff.toByte(), 0xd8.toByte(), 0xff.toByte()))

/** Valid UTF-8 without control bytes other than line breaks, tabs and form feeds. */
private fun isText(bytes: ByteArray): Boolean {
    if (bytes.isEmpty()) return false
    val sample = bytes.copyOf(minOf(bytes.size, 64 * 1024))
    if (sample.any { it in 0..31 && it.toInt() !in listOf(9, 10, 12, 13) }) return false
    val decoder = Charsets.UTF_8.newDecoder()
    return runCatching { decoder.decode(java.nio.ByteBuffer.wrap(sample)) }.isSuccess ||
        // A character cut at the end of the sample.
        (bytes.size > sample.size && runCatching { decoder.reset().decode(java.nio.ByteBuffer.wrap(sample, 0, sample.size - 3)) }.isSuccess)
}

/** A picture scaled down to about 1600 px on its long side, so a large photo stays light. */
internal fun decodePicture(bytes: ByteArray): ImageBitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= 1600) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

/** A drawn page and its characters. */
private class DrawnPage(val bitmap: ImageBitmap, val ratio: Float, val chars: List<PdfChar>)

/** A selection on one page: from the anchor to the focus, as caret positions. */
private data class Selection(val page: Int, val anchor: Int, val focus: Int) {
    val start get() = minOf(anchor, focus)
    val end get() = maxOf(anchor, focus)
}

/** The dark look matches the app; kept while the app runs. */
private var darkPages by mutableStateOf(true)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PdfPages(document: PdfDocument) {
    val context = LocalContext.current
    val toast = rememberToast(context)
    val shown = remember(document) { document.shownPages().toInt() }
    val total = remember(document) { document.pageCount().toInt() }
    val pages = remember(document) { mutableStateListOf<DrawnPage>() }
    var selection by remember(document) { mutableStateOf<Selection?>(null) }
    val dark = darkPages
    BoxWithConstraints(Modifier.fillMaxWidth().padding(12.dp)) {
        val width = with(LocalDensity.current) { maxWidth.roundToPx() }.coerceIn(320, 1400)
        // Pages are drawn one after another, so the first shows quickly.
        LaunchedEffect(document, dark, width) {
            for (index in 0 until shown) {
                val page = withContext(Dispatchers.Default) { document.page(index.toUInt(), width.toUInt(), dark) } ?: break
                val bitmap = BitmapFactory.decodeByteArray(page.png, 0, page.png.size)?.asImageBitmap() ?: break
                val drawn = DrawnPage(bitmap, page.ratio, page.chars)
                if (index < pages.size) pages[index] = drawn else pages.add(drawn)
            }
        }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val hasText = pages.any { it.chars.isNotEmpty() }
            Text(
                if (pages.isNotEmpty() && !hasText) pluralStringResource(R.plurals.itm_pdf_no_text, total, total)
                else pluralStringResource(R.plurals.itm_pdf_hint, total, total),
                color = Palette.Mute,
                style = MaterialTheme.typography.labelMedium,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                QuietButton(stringResource(if (dark) R.string.itm_pdf_light else R.string.itm_pdf_dark), { darkPages = !darkPages }, color = Palette.AccentText)
                val current = selection
                if (current != null && current.start < current.end) {
                    QuietButton(stringResource(R.string.copy), {
                        val text = textBetween(pages[current.page].chars, current.start, current.end)
                        Clipboard.copy(context, "Text", text, secret = true)
                        toast(context.getString(R.string.itm_text_copied))
                    }, color = Palette.AccentText)
                }
                if (hasText) {
                    QuietButton(stringResource(R.string.itm_copy_all_text), {
                        val text = pages.joinToString("\n\n") { textBetween(it.chars, 0, it.chars.size) }
                        Clipboard.copy(context, "Text", text, secret = true)
                        toast(context.getString(R.string.itm_text_copied))
                    }, color = Palette.AccentText)
                }
            }
            pages.forEachIndexed { index, page ->
                PdfPageView(
                    page,
                    dark,
                    selection?.takeIf { it.page == index },
                    onSelect = { anchor, focus -> selection = Selection(index, anchor, focus) },
                    onClear = { selection = null },
                )
            }
            if (total > shown) {
                Text(stringResource(R.string.itm_pdf_more, shown, total), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

@Composable
private fun PdfPageView(page: DrawnPage, dark: Boolean, selection: Selection?, onSelect: (Int, Int) -> Unit, onClear: () -> Unit) {
    val highlight = Palette.Accent.copy(alpha = 0.35f)
    var anchor by remember(page) { mutableStateOf(0) }
    Box(
        Modifier
            .fillMaxWidth()
            .aspectRatio(page.ratio)
            .clip(RoundedCornerShape(4.dp))
            .background(if (dark) Color(0xFF1B1B26) else Color.White)
            .border(1.dp, Palette.Line, RoundedCornerShape(4.dp))
            .pointerInput(page) {
                fun spot(offset: Offset) = spotAt(page.chars, page.ratio, offset.x / size.width, offset.y / size.height)
                detectDragGesturesAfterLongPress(
                    onDragStart = { offset ->
                        val word = wordAt(page.chars, spot(offset))
                        anchor = word.first
                        onSelect(word.first, word.last + 1)
                    },
                    onDrag = { change, _ ->
                        val at = spot(change.position)
                        // Dragging back past the word keeps it selected from its end.
                        onSelect(anchor, at)
                    },
                )
            }
            .pointerInput(page) {
                fun selectWord(offset: Offset) {
                    val word = wordAt(page.chars, spotAt(page.chars, page.ratio, offset.x / size.width, offset.y / size.height))
                    anchor = word.first
                    onSelect(word.first, word.last + 1)
                }
                // A long press is handled here too, so lifting the finger isn't taken as a tap that
                // clears what it just selected.
                detectTapGestures(onDoubleTap = ::selectWord, onLongPress = ::selectWord, onTap = { onClear() })
            },
    ) {
        Image(page.bitmap, null, contentScale = ContentScale.FillBounds, modifier = Modifier.fillMaxSize())
        if (selection != null && selection.start < selection.end) {
            val boxes = highlightBoxes(page.chars, selection.start, selection.end)
            Canvas(Modifier.fillMaxSize()) {
                for (box in boxes) {
                    drawRect(
                        highlight,
                        topLeft = Offset(box[0] * size.width, box[1] * size.height),
                        size = Size((box[2] - box[0]) * size.width, (box[3] - box[1]) * size.height),
                    )
                }
            }
        }
    }
}

/** The text of characters [from, to), with the separators the PDF implies. */
private fun textBetween(chars: List<PdfChar>, from: Int, to: Int): String = buildString {
    for (at in from until minOf(to, chars.size)) {
        if (at > from) append(chars[at].before)
        append(chars[at].text)
    }
}

/**
 * The caret position nearest a point (fractions of the page): before the character under it, or
 * after it on its right half. Lines count more than columns. Same as keycove-pdf's `spot_at`.
 */
private fun spotAt(chars: List<PdfChar>, ratio: Float, x: Float, y: Float): Int {
    var best = -1
    var bestScore = Float.MAX_VALUE
    chars.forEachIndexed { index, char ->
        val dy = if (y < char.top) char.top - y else if (y > char.bottom) y - char.bottom else 0f
        val dx = if (x < char.left) char.left - x else if (x > char.right) x - char.right else 0f
        val score = dy * 6f + dx * ratio
        if (score < bestScore) {
            bestScore = score
            best = index
        }
    }
    if (best < 0) return 0
    val char = chars[best]
    return if (x > (char.left + char.right) / 2f) best + 1 else best
}

/** The word around a caret position, as a range of characters. */
private fun wordAt(chars: List<PdfChar>, at: Int): IntRange {
    fun isWord(index: Int) = index in chars.indices && chars[index].text.any { it.isLetterOrDigit() }
    val start0 = when {
        isWord(at) -> at
        at > 0 && isWord(at - 1) -> at - 1
        else -> return at until minOf(at + 1, chars.size)
    }
    var start = start0
    while (start > 0 && isWord(start - 1) && chars[start].before.isEmpty()) start--
    var end = start0 + 1
    while (end < chars.size && isWord(end) && chars[end].before.isEmpty()) end++
    return start until end
}

/** One box a line for the characters [from, to). */
private fun highlightBoxes(chars: List<PdfChar>, from: Int, to: Int): List<FloatArray> {
    val boxes = mutableListOf<FloatArray>()
    for (at in from until minOf(to, chars.size)) {
        val char = chars[at]
        val last = boxes.lastOrNull()
        if (last != null && char.before != "\n" && kotlin.math.abs(char.top - last[1]) < (last[3] - last[1]) * 0.5f) {
            last[0] = minOf(last[0], char.left)
            last[1] = minOf(last[1], char.top)
            last[2] = maxOf(last[2], char.right)
            last[3] = maxOf(last[3], char.bottom)
        } else {
            boxes.add(floatArrayOf(char.left, char.top, char.right, char.bottom))
        }
    }
    return boxes
}
