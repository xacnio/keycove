package dev.xacnio.keycove.ui.item

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Label
import androidx.compose.material.icons.automirrored.outlined.Notes
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.AlternateEmail
import androidx.compose.material.icons.outlined.Badge
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.CreditCard
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.automirrored.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Password
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Phone
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Terminal
import androidx.compose.material.icons.outlined.TextFields
import androidx.compose.material.icons.outlined.VerifiedUser
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material.icons.outlined.WorkspacePremium
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Palette
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.kindInfo

/** The screens' bar: back on the left, actions on the right, an optional title. */
@Composable
internal fun ItemTopBar(onBack: () -> Unit, title: String? = null, actions: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, stringResource(R.string.back)) }
        if (title != null) {
            Text(
                title,
                style = MaterialTheme.typography.titleLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).padding(start = 4.dp),
            )
        } else {
            Spacer(Modifier.weight(1f))
        }
        actions()
    }
}

/** The desktop's kind icons, by `KindInfo.glyph`. */
internal fun glyphIcon(glyph: String): ImageVector = when (glyph) {
    "User" -> Icons.Outlined.Person
    "Card" -> Icons.Outlined.CreditCard
    "Identity" -> Icons.Outlined.Badge
    "Note" -> Icons.Outlined.Description
    "Clock" -> Icons.Outlined.Schedule
    "Passkey" -> Icons.Outlined.Key
    "File" -> Icons.AutoMirrored.Outlined.InsertDriveFile
    "Server" -> Icons.Outlined.Dns
    "Terminal" -> Icons.Outlined.Terminal
    "Wallet" -> Icons.Outlined.AccountBalanceWallet
    "Code" -> Icons.Outlined.Code
    "License" -> Icons.Outlined.WorkspacePremium
    "Wifi" -> Icons.Outlined.Wifi
    "Certificate" -> Icons.Outlined.VerifiedUser
    else -> Icons.AutoMirrored.Outlined.Label
}

/** Icons for the custom field kinds (`FieldKindInfo.key`). */
internal fun fieldKindIcon(key: String): ImageVector = when (key) {
    "hidden" -> Icons.Outlined.Password
    "multiline" -> Icons.AutoMirrored.Outlined.Notes
    "multiline_hidden" -> Icons.Outlined.Lock
    "url" -> Icons.Outlined.Link
    "email" -> Icons.Outlined.AlternateEmail
    "phone" -> Icons.Outlined.Phone
    else -> Icons.Outlined.TextFields
}

/** `hue` is 0–1, as the vault gives it. */
private fun hsl(hue: Float, saturation: Float, lightness: Float) =
    Color.hsl((hue.coerceIn(0f, 1f) * 360f) % 360f, saturation, lightness)

/** The desktop's monogram: a dark gradient in the item's hue with a light letter. */
@Composable
internal fun Monogram(title: String, hue: Float, size: Dp) {
    Box(
        Modifier
            .size(size)
            .clip(RoundedCornerShape(size * 0.28f))
            .background(Brush.linearGradient(listOf(hsl(hue, .55f, .30f), hsl(hue, .50f, .19f)))),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            title.trim().firstOrNull()?.uppercase() ?: "?",
            color = hsl(hue, .90f, .80f),
            fontWeight = FontWeight.SemiBold,
            fontSize = (size.value * 0.42f).sp,
        )
    }
}

/** A kind's icon on the same kind of tile (for the kinds kept as named values). */
@Composable
internal fun GlyphTile(glyph: String, hue: Float, size: Dp) {
    Box(
        Modifier
            .size(size)
            .clip(RoundedCornerShape(size * 0.28f))
            .background(Brush.linearGradient(listOf(hsl(hue, .55f, .30f), hsl(hue, .50f, .19f)))),
        contentAlignment = Alignment.Center,
    ) {
        Icon(glyphIcon(glyph), null, tint = hsl(hue, .90f, .80f), modifier = Modifier.size(size * 0.5f))
    }
}

/** The item's picture, as on the desktop: a card's thumbnail, a kind tile, or a monogram. */
@Composable
internal fun ItemBadge(item: Item, size: Dp) {
    val card = item.card
    val info = androidx.compose.runtime.remember(item.kind) { kindInfo(item.kind) }
    when {
        item.kind == "card" && card != null -> CardThumbnail(card.colors, card.network, size * 1.55f)
        info != null && info.hasValues -> GlyphTile(info.glyph, info.hue, size)
        else -> Monogram(item.title, item.hue, size)
    }
}

/** A selectable chip (choices, card type, kind picker). */
@Composable
internal fun ChoiceChip(text: String, selected: Boolean, onClick: () -> Unit, icon: ImageVector? = null) {
    val shape = RoundedCornerShape(10.dp)
    Row(
        Modifier
            .heightIn(min = 40.dp)
            .clip(shape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.18f) else Palette.Field)
            .border(1.dp, if (selected) Palette.Accent else Palette.Line, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = if (selected) Palette.AccentText else Palette.Mute, modifier = Modifier.size(16.dp))
        Text(text, color = if (selected) Palette.Text else Palette.Dim, style = MaterialTheme.typography.labelLarge)
    }
}

/** A small coloured status pill (certificate validity, key check). */
@Composable
internal fun StatusChip(text: String, color: Color, icon: ImageVector? = null) {
    val shape = RoundedCornerShape(8.dp)
    Row(
        Modifier
            .clip(shape)
            .background(color.copy(alpha = 0.12f))
            .border(1.dp, color.copy(alpha = 0.35f), shape)
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = color, modifier = Modifier.size(13.dp))
        Text(text, color = color, style = MaterialTheme.typography.labelMedium)
    }
}

/** A coloured note across the screen (card expiry, save errors). */
@Composable
internal fun Banner(text: String, color: Color, icon: ImageVector? = null, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(color.copy(alpha = 0.10f))
            .border(1.dp, color.copy(alpha = 0.35f), shape)
            .padding(horizontal = 14.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = color, modifier = Modifier.size(18.dp))
        Text(text, color = color, style = MaterialTheme.typography.bodyMedium)
    }
}

/** "3 min ago", in the phone's language. */
internal fun relativeTime(ms: Long): String =
    DateUtils.getRelativeTimeSpanString(ms, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString()

internal fun withScheme(url: String): String = if ("://" in url) url else "https://$url"

/** The host of an address typed with or without its scheme. */
internal fun hostOf(url: String): String = runCatching { Uri.parse(withScheme(url.trim())).host.orEmpty() }.getOrDefault("")

/** Opens [intent], or says that nothing on the phone can. */
internal fun Context.launch(intent: Intent) {
    try {
        startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: Exception) {
        Toast.makeText(this, getString(R.string.itm_no_app), Toast.LENGTH_SHORT).show()
    }
}

/** "Mastercard" for "mastercard": the network's name when it has no drawn mark. */
internal fun networkName(key: String): String = when (key) {
    "amex" -> "American Express"
    "unionpay" -> "UnionPay"
    "jcb" -> "JCB"
    "diners" -> "Diners Club"
    "mir" -> "MIR"
    else -> key.replaceFirstChar { it.uppercase() }
}

/** `(year, month)` of an "MM/YY" or "MM/YYYY" expiry, or null. */
internal fun parseExpiry(text: String): Pair<Int, Int>? {
    val parts = text.trim().split('/', '-', '.', ' ').filter { it.isNotEmpty() }
    if (parts.size != 2) return null
    val month = parts[0].toIntOrNull() ?: return null
    var year = parts[1].toIntOrNull() ?: return null
    if (month !in 1..12) return null
    if (year < 100) year += 2000
    return year to month
}

internal fun isExpired(text: String): Boolean {
    val (year, month) = parseExpiry(text) ?: return false
    val now = java.util.Calendar.getInstance()
    val thisYear = now.get(java.util.Calendar.YEAR)
    val thisMonth = now.get(java.util.Calendar.MONTH) + 1
    return year < thisYear || (year == thisYear && month < thisMonth)
}
