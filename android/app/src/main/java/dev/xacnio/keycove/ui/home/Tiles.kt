package dev.xacnio.keycove.ui.home

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Badge
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.ConfirmationNumber
import androidx.compose.material.icons.outlined.CreditCard
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.GppGood
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Sell
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material.icons.outlined.WorkspacePremium
import androidx.compose.material3.Icon
import androidx.compose.runtime.getValue
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.CardSummary
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KindInfo
import uniffi.keycove_mobile.kinds

/** The kinds, as the library names and draws them; read once. */
object Kinds {
    val all: List<KindInfo> by lazy { kinds() }
    private val byKey by lazy { all.associateBy { it.kind } }
    fun of(kind: String): KindInfo? = byKey[kind]
    val technical: Set<String> by lazy { all.filter { it.technical }.map { it.kind }.toSet() }
}

/** The desktop's icon names, drawn with the closest Material icon. */
fun glyphIcon(glyph: String): ImageVector = when (glyph) {
    "User" -> Icons.Outlined.Person
    "Card" -> Icons.Outlined.CreditCard
    "Identity" -> Icons.Outlined.Badge
    "Note" -> Icons.Outlined.Description
    "Clock", "Otp" -> Icons.Outlined.Schedule
    "Passkey" -> Icons.Outlined.Fingerprint
    "File" -> Icons.Outlined.InsertDriveFile
    "Server" -> Icons.Outlined.Dns
    "Terminal" -> Icons.Outlined.Terminal
    "Wallet" -> Icons.Outlined.AccountBalanceWallet
    "Code" -> Icons.Outlined.Code
    "License" -> Icons.Outlined.ConfirmationNumber
    "Wifi" -> Icons.Outlined.Wifi
    "Certificate" -> Icons.Outlined.WorkspacePremium
    "Star" -> Icons.Outlined.Star
    "Grid" -> Icons.Outlined.GridView
    "Trash" -> Icons.Outlined.Delete
    "ShieldCheck" -> Icons.Outlined.GppGood
    "Sparkle" -> Icons.Outlined.AutoAwesome
    "Lock" -> Icons.Outlined.Lock
    else -> Icons.Outlined.Sell
}

fun kindIcon(kind: String): ImageVector = glyphIcon(Kinds.of(kind)?.glyph ?: "Tag")

/** A technical kind's sidebar colour on desktop: `hsl(hue, .75, .68)`. */
fun hueColor(hue: Float): Color = Color.hsl(hue * 360f, 0.75f, 0.68f)

/** Each category's icon colour, as in the desktop's sidebar. */
fun kindColor(kind: String): Color = when (kind) {
    "login" -> Color(0xFF6AA8FF)
    "authenticator" -> Color(0xFFA98BFF)
    "passkey" -> Color(0xFF35D0BD)
    "card" -> Color(0xFFFF9A4D)
    "identity" -> Color(0xFF56D68A)
    "note" -> Color(0xFFF47BB8)
    "other" -> Color(0xFF9AA3B8)
    else -> hueColor(Kinds.of(kind)?.hue ?: 0.6f)
}

val FavoriteColor = Color(0xFFF5C04A)
val GeneratorColor = Color(0xFF5ED8F0)

/** One quiet square for every item without a picture, as on the desktop: no colour per kind. */
private fun Modifier.plainTile(size: Dp): Modifier {
    val shape = RoundedCornerShape(size * 0.25f)
    return size(size).clip(shape).background(Color.White.copy(alpha = 0.05f)).border(1.dp, Palette.Line, shape)
}

/** The letter tile: the title's hue, its first letter or digit. */
@Composable
fun Monogram(title: String, size: Dp) {
    val letter = title.firstOrNull { it.isLetterOrDigit() }?.uppercase() ?: "•"
    Box(
        Modifier.plainTile(size),
        contentAlignment = Alignment.Center,
    ) {
        Text(letter, color = Palette.Dim, fontWeight = FontWeight.SemiBold, fontSize = (size.value * 0.42f).sp)
    }
}

/** A kind's tile: its glyph on its hue. */
@Composable
fun GlyphTile(icon: ImageVector, size: Dp) {
    Box(
        Modifier.plainTile(size),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, null, tint = Palette.Dim, modifier = Modifier.size(size * 0.5f))
    }
}

private class SiteIcon(val image: ImageBitmap, val look: Look)

private enum class Look { Inset, Light, Full }

private object SiteIcons {
    private val cache = LruCache<String, SiteIcon>(96)
    private val failed = java.util.Collections.synchronizedSet(HashSet<String>())

    fun cached(base64: String): SiteIcon? = cache.get(base64)

    fun broken(base64: String): Boolean = base64 in failed

    /** Decodes off the main thread (and once): a list's first screen would wait for every icon. */
    suspend fun loadAsync(base64: String): SiteIcon? =
        cached(base64) ?: kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) { load(base64) }

    fun load(base64: String): SiteIcon? {
        cache.get(base64)?.let { return it }
        if (base64 in failed) return null
        val bitmap = try {
            val bytes = Base64.decode(base64.trim(), Base64.DEFAULT)
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (_: IllegalArgumentException) {
            null
        }
        if (bitmap == null) {
            failed += base64
            return null
        }
        val icon = SiteIcon(bitmap.asImageBitmap(), lookOf(bitmap))
        cache.put(base64, icon)
        return icon
    }

    /** As the desktop decides: opaque squares fill the tile, dark see-through logos get a light one. */
    private fun lookOf(bitmap: Bitmap): Look {
        val width = bitmap.width
        val height = bitmap.height
        val pixels = IntArray(width * height)
        bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
        var weight = 0f
        var luminance = 0f
        var clear = 0
        for (pixel in pixels) {
            val alpha = (pixel ushr 24) / 255f
            if (alpha < 0.5f) clear++
            val r = ((pixel shr 16) and 0xFF) / 255f
            val g = ((pixel shr 8) and 0xFF) / 255f
            val b = (pixel and 0xFF) / 255f
            luminance += alpha * (0.2126f * r + 0.7152f * g + 0.0722f * b)
            weight += alpha
        }
        fun solid(x: Int, y: Int) = (pixels[y * width + x] ushr 24) >= 0xF0
        val count = pixels.size
        if (width == height && clear * 50 < count && solid(0, 0) && solid(width - 1, 0) && solid(0, height - 1) && solid(width - 1, height - 1)) {
            return Look.Full
        }
        val seeThrough = clear * 10 > count
        return if (seeThrough && weight > 0f && luminance / weight < 0.32f) Look.Light else Look.Inset
    }
}

/** The site's icon in a tile, or false when it can't be read. */
@Composable
private fun SiteTile(base64: String, size: Dp): Boolean {
    if (SiteIcons.broken(base64)) return false
    val loaded by androidx.compose.runtime.produceState(SiteIcons.cached(base64), base64) {
        if (value == null) value = SiteIcons.loadAsync(base64)
    }
    val icon = loaded
    if (icon == null) {
        // Still decoding: an empty tile in its place, so the row doesn't change once it comes.
        if (SiteIcons.broken(base64)) return false
        Box(Modifier.plainTile(size))
        return true
    }
    val shape = RoundedCornerShape(size * 0.25f)
    if (icon.look == Look.Full) {
        Image(icon.image, null, Modifier.size(size).clip(shape), contentScale = ContentScale.Crop)
    } else {
        Box(
            Modifier.size(size).clip(shape).background(if (icon.look == Look.Light) Color(0xFFE4E4E7) else Palette.Raised),
            contentAlignment = Alignment.Center,
        ) {
            Image(icon.image, null, Modifier.size(size * 0.66f), contentScale = ContentScale.Fit)
        }
    }
    return true
}

/** How wide a card's picture is beside a square tile of [size]. */
fun cardWidth(size: Dp): Dp = size * 1.55f

/**
 * The picture before an item's title, as the desktop draws it: a small card for cards, the
 * site's icon when there is one, the kind's glyph for technical kinds, a letter for the rest.
 */
@Composable
fun ItemBadge(item: Item, size: Dp = 40.dp) {
    val card = item.card
    if (item.kind == "card" && card != null) {
        CardThumb(card, cardWidth(size))
        return
    }
    val icon = item.icon
    if (icon != null && SiteTile(icon, size)) return
    val info = Kinds.of(item.kind)
    if (info != null && info.hasValues) {
        GlyphTile(glyphIcon(info.glyph), size)
    } else {
        Monogram(item.title, size)
    }
}

private fun rgb(value: UInt) = Color(0xFF000000.toInt() or value.toInt())

/** A card in miniature: the bank's gradient and the network's mark in the corner. */
@Composable
fun CardThumb(card: CardSummary, width: Dp) {
    val height = width / 1.586f
    val k = width.value / 38f
    Box(
        Modifier
            .size(width, height)
            .clip(RoundedCornerShape((4f * k).dp))
            .background(Brush.linearGradient(listOf(rgb(card.colors.top), rgb(card.colors.bottom)), start = Offset.Zero, end = Offset.Infinite))
            .border(1.dp, Color.White.copy(alpha = 0.1f), RoundedCornerShape((4f * k).dp))
            .padding((3f * k).dp),
        contentAlignment = Alignment.BottomEnd,
    ) {
        card.network?.let { NetworkMark(it, k * 0.36f) }
    }
}

/** The card network's mark, small: two circles for Mastercard and Maestro, a word for the rest. */
@Composable
fun NetworkMark(network: String, k: Float) {
    when (network.lowercase()) {
        "mastercard", "maestro" -> {
            val second = if (network.lowercase() == "maestro") Color(0xFF00A2E5) else Color(0xFFF79E1B)
            val d = (22f * k).dp
            Canvas(Modifier.width(d * 1.6f).height(d)) {
                val r = size.height / 2
                drawCircle(Color(0xFFEB001B), r, Offset(r, r))
                drawCircle(second.copy(alpha = 0.92f), r, Offset(size.width - r, r))
            }
        }
        "amex", "american express" -> Box(
            Modifier.clip(RoundedCornerShape((3f * k).dp)).background(Color(0xFF1F72CD)).padding(horizontal = (3f * k).dp),
        ) {
            Text("AMEX", color = Color.White, fontWeight = FontWeight.Bold, fontSize = (16f * k).sp, lineHeight = (18f * k).sp)
        }
        else -> Text(
            when (network.lowercase()) {
                "visa" -> "VISA"
                "troy" -> "troy"
                else -> network.uppercase()
            },
            color = Color.White.copy(alpha = 0.95f),
            fontWeight = FontWeight.Bold,
            fontSize = (18f * k).sp,
            lineHeight = (18f * k).sp,
        )
    }
}

/** EXPIRED / EXPIRING for cards and certificates; nothing while valid. */
@Composable
fun ExpiryTag(expiry: String?) {
    val (text, color) = when (expiry) {
        "expired" -> stringResource(R.string.home_badge_expired) to Palette.Danger
        "soon" -> stringResource(R.string.home_badge_expiring) to Palette.Warn
        else -> return
    }
    Box(
        Modifier.clip(RoundedCornerShape(4.dp)).background(color.copy(alpha = 0.14f)).padding(horizontal = 5.dp, vertical = 1.dp),
    ) {
        Text(text, color = color, fontFamily = GeistMono, fontWeight = FontWeight.SemiBold, fontSize = 9.sp, lineHeight = 14.sp)
    }
}

/** A card's bank and network as a small coloured chip under its title. */
@Composable
fun CardChip(card: CardSummary) {
    val words = listOfNotNull(card.issuer, card.network?.replaceFirstChar { it.uppercase() }).joinToString(" · ")
    if (words.isEmpty()) return
    Row(
        Modifier
            .clip(RoundedCornerShape(5.dp))
            .background(rgb(card.colors.base).copy(alpha = 0.28f))
            .border(1.dp, rgb(card.colors.base).copy(alpha = 0.5f), RoundedCornerShape(5.dp))
            .padding(horizontal = 6.dp, vertical = 1.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(words, color = Palette.Text, fontSize = 11.sp, lineHeight = 15.sp, maxLines = 1)
    }
}
