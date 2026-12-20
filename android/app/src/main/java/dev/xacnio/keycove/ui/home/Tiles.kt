package dev.xacnio.keycove.ui.home

import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import dev.xacnio.keycove.ui.item.CardTile
import uniffi.keycove_mobile.CardSummary
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KindInfo
import uniffi.keycove_mobile.kinds
import uniffi.keycove_mobile.siteIconLook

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
    return size(size).clip(shape).background(Palette.ink(0.05f)).border(1.dp, Palette.Line, shape)
}

/** The letter tile: the library's initial ([Item.initial]: the first letter or digit, uppercase), on the quiet tile. */
@Composable
fun Monogram(initial: String?, size: Dp) {
    val letter = initial ?: "?"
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
        val icon = SiteIcon(bitmap.asImageBitmap(), lookOf(base64))
        cache.put(base64, icon)
        return icon
    }

    /**
     * The library's rule, the same on every device: opaque squares fill the tile, dark
     * see-through logos get a light one, the rest sit inset.
     */
    private fun lookOf(base64: String): Look = when (runCatching { siteIconLook(base64) }.getOrNull()) {
        "full" -> Look.Full
        "light" -> Look.Light
        else -> Look.Inset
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

/**
 * The picture before an item's title, as the desktop draws it, always a square of [size]: the
 * bank's tile for cards, the site's icon when there is one, the kind's glyph for technical
 * kinds, a letter for the rest.
 */
@Composable
fun ItemBadge(item: Item, size: Dp = 40.dp) {
    val card = item.card
    if (item.kind == "card" && card != null) {
        CardTile(card.colors, card.networkKey, card.network, size)
        return
    }
    val icon = item.icon
    if (icon != null && SiteTile(icon, size)) return
    val info = Kinds.of(item.kind)
    if (info != null && info.hasValues) {
        GlyphTile(glyphIcon(info.glyph), size)
    } else {
        Monogram(item.initial, size)
    }
}

private fun rgb(value: UInt) = Color(0xFF000000.toInt() or value.toInt())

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
    // The network as the library names it ("American Express", "Mastercard").
    val words = listOfNotNull(card.issuer, card.network).joinToString(" · ")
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
