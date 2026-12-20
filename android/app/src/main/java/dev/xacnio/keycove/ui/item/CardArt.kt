package dev.xacnio.keycove.ui.item

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.material3.LocalTextStyle
import androidx.compose.ui.unit.Density
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import kotlin.math.roundToInt
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Contactless
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.Geist
import dev.xacnio.keycove.ui.GeistMono
import uniffi.keycove_mobile.cardNetworkName
import uniffi.keycove_mobile.printedCardNumber
import uniffi.keycove_mobile.CardColors

/** Width to height of a payment card. */
internal const val CARD_RATIO = 1.586f

private fun white(alpha: Float) = Color.White.copy(alpha = alpha)

internal fun rgb(value: UInt): Color = Color(0xFF000000.toInt() or value.toInt())

private fun cardBrush(colors: CardColors) = Brush.linearGradient(listOf(rgb(colors.top), rgb(colors.bottom)))

/** Sizes on the card scale with its width, as on the desktop (designed at 360 wide). */
private class Scale(val k: Float, private val density: androidx.compose.ui.unit.Density) {
    fun dp(value: Float): Dp = (value * k).dp
    fun sp(value: Float): TextUnit = with(density) { (value * k).dp.toSp() }
}

/**
 * What the card shows, from the number lookup. [network] is the network's name, [networkKey]
 * the key its mark is drawn by (null for a network Keycove doesn't know).
 */
internal class CardLook(
    val colors: CardColors,
    val issuer: String?,
    val productLine: String,
    val network: String?,
    val networkKey: String?,
)

/**
 * The front of the card. Each printed value copies itself through [onCopy] ("number", "holder",
 * "expiry") when given; [reveal] shows the whole number; [actions] sit at the end of the number line.
 */
@Composable
internal fun CardFront(
    look: CardLook,
    digits: String,
    formatted: String,
    holder: String,
    expiry: String,
    reveal: Boolean,
    modifier: Modifier = Modifier,
    onCopy: ((String) -> Unit)? = null,
    actions: (@Composable () -> Unit)? = null,
) {
    PrintedText {
    BoxWithConstraints(modifier.fillMaxWidth().aspectRatio(CARD_RATIO)) {
        val s = Scale(maxWidth.value / 360f, LocalDensity.current)
        val shape = RoundedCornerShape(s.dp(14f))
        val expired = isExpired(expiry)
        Column(
            Modifier
                .fillMaxSize()
                .clip(shape)
                .background(cardBrush(look.colors))
                .border(1.dp, white(0.09f), shape)
                .padding(horizontal = s.dp(22f), vertical = s.dp(18f)),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(s.dp(12f))) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(s.dp(2f))) {
                    val bank = look.issuer ?: if (digits.length >= 6) stringResource(R.string.itm_card) else ""
                    Text(
                        bank, fontFamily = Geist, fontWeight = FontWeight.SemiBold, fontSize = s.sp(15f), color = white(0.95f),
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    if (look.productLine.isNotEmpty()) {
                        Text(look.productLine, fontFamily = Geist, fontSize = s.sp(10.5f), color = white(0.62f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                Icon(Icons.Outlined.Contactless, null, tint = white(0.7f), modifier = Modifier.size(s.dp(20f)))
            }
            Chip(s)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Printed("number", onCopy, s) {
                    Text(
                        printedCardNumber(digits, formatted, reveal).replace(" ", "  "),
                        fontFamily = GeistMono, fontWeight = FontWeight.Medium, fontSize = s.sp(18f), color = white(0.94f),
                        maxLines = 1, softWrap = false,
                    )
                }
                Spacer(Modifier.weight(1f))
                actions?.invoke()
            }
            Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(s.dp(18f))) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(s.dp(3f))) {
                    Caption(stringResource(R.string.itm_card_holder_caption), s)
                    Printed("holder", onCopy.takeIf { holder.isNotEmpty() }, s) {
                        FitText(
                            holder.ifEmpty { stringResource(R.string.itm_card_full_name) }.uppercase(),
                            fontFamily = Geist, fontWeight = FontWeight.Medium, fontSize = s.sp(12f),
                            color = white(if (holder.isEmpty()) 0.45f else 0.92f),
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(s.dp(3f))) {
                    if (expired) {
                        Text(
                            stringResource(R.string.itm_card_expired_caption), fontFamily = Geist, fontWeight = FontWeight.Bold,
                            fontSize = s.sp(8.5f), color = Color.hsl(0f, 0.95f, 0.78f),
                        )
                    } else {
                        Caption(stringResource(R.string.itm_card_valid_thru), s)
                    }
                    Printed("expiry", onCopy.takeIf { expiry.isNotEmpty() }, s) {
                        Text(
                            expiry.ifEmpty { stringResource(R.string.itm_card_mm_yy) },
                            fontFamily = GeistMono, fontSize = s.sp(12f), maxLines = 1, softWrap = false,
                            color = if (expired) Color.White else white(if (expiry.isEmpty()) 0.45f else 0.92f),
                            modifier = if (expired) {
                                Modifier
                                    .clip(RoundedCornerShape(s.dp(3f)))
                                    .background(Color.hsl(0f, 0.85f, 0.5f, 0.85f))
                                    .padding(horizontal = s.dp(4f))
                            } else {
                                Modifier
                            },
                        )
                    }
                }
                Box(Modifier.height(s.dp(30f)), contentAlignment = Alignment.BottomEnd) {
                    look.network?.let { NetworkMark(look.networkKey, it, s.k) }
                }
            }
        }
    }
    }
}

/** A secret printed on the back: its caption, the value (or dots) and its buttons. */
internal class BackValue(val label: String, val shown: String, val revealed: Boolean, val onReveal: () -> Unit, val onCopy: () -> Unit)

/** The back: magnetic stripe, the signature panel with the security code, then the PIN. */
@Composable
internal fun CardBack(look: CardLook, values: List<BackValue>, modifier: Modifier = Modifier) {
    PrintedText {
    BoxWithConstraints(modifier.fillMaxWidth().aspectRatio(CARD_RATIO)) {
        val s = Scale(maxWidth.value / 360f, LocalDensity.current)
        val shape = RoundedCornerShape(s.dp(14f))
        Column(
            Modifier
                .fillMaxSize()
                .clip(shape)
                .background(cardBrush(look.colors))
                .border(1.dp, white(0.09f), shape)
                .padding(top = s.dp(18f), bottom = s.dp(16f)),
            verticalArrangement = Arrangement.spacedBy(s.dp(10f)),
        ) {
            Box(Modifier.fillMaxWidth().height(s.dp(36f)).background(Color.Black.copy(alpha = 0.92f)))
            Column(Modifier.padding(horizontal = s.dp(20f)), verticalArrangement = Arrangement.spacedBy(s.dp(6f))) {
                values.forEachIndexed { index, value -> BackValueBox(value, signature = index == 0, s) }
            }
            Spacer(Modifier.weight(1f))
            Row(Modifier.fillMaxWidth().padding(horizontal = s.dp(20f)), verticalAlignment = Alignment.Bottom) {
                Text(look.issuer.orEmpty(), fontFamily = Geist, fontSize = s.sp(10f), color = white(0.55f), modifier = Modifier.weight(1f))
                look.network?.let { NetworkMark(look.networkKey, it, s.k * 0.8f) }
            }
        }
    }
    }
}

@Composable
private fun BackValueBox(value: BackValue, signature: Boolean, s: Scale) {
    Column(verticalArrangement = Arrangement.spacedBy(s.dp(3f))) {
        Text(value.label, fontFamily = Geist, fontWeight = FontWeight.Medium, fontSize = s.sp(8.5f), color = white(0.55f))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(s.dp(4f))) {
            if (signature) {
                Box(
                    Modifier
                        .weight(1f)
                        .height(s.dp(28f))
                        .clip(RoundedCornerShape(topStart = s.dp(4f), bottomStart = s.dp(4f)))
                        .background(Brush.horizontalGradient(listOf(Color.hsl(0f, 0f, 0.9f), Color.hsl(0f, 0f, 0.8f)))),
                )
            }
            Box(
                Modifier
                    .widthIn(min = s.dp(58f))
                    .height(s.dp(28f))
                    .offset(x = if (signature) (-4).dp else 0.dp)
                    .clip(RoundedCornerShape(s.dp(4f)))
                    .background(Color.hsl(0f, 0f, 0.97f))
                    .clickable(onClick = value.onCopy)
                    .padding(horizontal = s.dp(10f)),
                contentAlignment = Alignment.Center,
            ) {
                Text(value.shown, fontFamily = GeistMono, fontWeight = FontWeight.SemiBold, fontSize = s.sp(14f), color = Color.hsl(0f, 0f, 0.1f))
            }
            CardButton(if (value.revealed) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility, value.onReveal)
            CardButton(Icons.Outlined.ContentCopy, value.onCopy)
            if (!signature) Spacer(Modifier.weight(1f))
        }
    }
}

/** A round button drawn on the card. */
@Composable
internal fun CardButton(icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit, description: String? = null) {
    Box(
        Modifier.size(36.dp).clip(CircleShape).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, description, tint = white(0.85f), modifier = Modifier.size(18.dp))
    }
}

@Composable
private fun Caption(text: String, s: Scale) {
    Text(text, fontFamily = Geist, fontWeight = FontWeight.Medium, fontSize = s.sp(8.5f), color = white(0.5f), maxLines = 1)
}

/**
 * Card print keeps its size whatever the phone's font size is: the card itself does not grow, so a
 * larger font (or its taller lines) would push the bottom line out of the card.
 */
@Composable
private fun PrintedText(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density, 1f),
        LocalTextStyle provides LocalTextStyle.current.copy(lineHeight = TextUnit.Unspecified),
        content = content,
    )
}

/** One line that shrinks down to [smallest] of its size to fit a long name, and only then ends in "…". */
@Composable
private fun FitText(text: String, fontFamily: FontFamily, fontWeight: FontWeight, fontSize: TextUnit, color: Color, smallest: Float = 0.62f) {
    var scale by remember(text) { mutableFloatStateOf(1f) }
    var settled by remember(text) { mutableStateOf(false) }
    Text(
        text, fontFamily = fontFamily, fontWeight = fontWeight, fontSize = fontSize * scale, color = color,
        maxLines = 1, softWrap = false, overflow = if (scale <= smallest) TextOverflow.Ellipsis else TextOverflow.Clip,
        onTextLayout = { layout ->
            if (layout.didOverflowWidth && scale > smallest) scale = maxOf(smallest, scale * 0.92f) else settled = true
        },
        // Hidden while it is still being sized, so a long name does not flash cut off first.
        modifier = Modifier.drawWithContent { if (settled) drawContent() },
    )
}

/** A printed value that copies itself when tapped. */
@Composable
private fun Printed(key: String, onCopy: ((String) -> Unit)?, s: Scale, content: @Composable () -> Unit) {
    if (onCopy == null) {
        content()
        return
    }
    Box(
        Modifier
            .offset(x = -s.dp(6f))
            .clip(RoundedCornerShape(s.dp(5f)))
            .clickable { onCopy(key) }
            .heightIn(min = s.dp(24f))
            .padding(horizontal = s.dp(6f), vertical = s.dp(3f)),
        contentAlignment = Alignment.CenterStart,
    ) { content() }
}

/** The contact chip. */
@Composable
private fun Chip(s: Scale) {
    Column(
        Modifier
            .size(width = s.dp(36f), height = s.dp(27f))
            .clip(RoundedCornerShape(s.dp(5f)))
            .background(Brush.linearGradient(listOf(Color.hsl(43f, 0.55f, 0.78f), Color.hsl(40f, 0.45f, 0.52f))))
            .padding(horizontal = s.dp(3f)),
        verticalArrangement = Arrangement.spacedBy(s.dp(5f), Alignment.CenterVertically),
    ) {
        repeat(3) {
            Box(Modifier.fillMaxWidth().height(maxOf(s.dp(1f), 1.dp)).background(Color.hsl(40f, 0.35f, 0.28f, 0.55f)))
        }
    }
}

/**
 * The network's mark by its [key] (`CardInfo.networkKey`): a wordmark, or Mastercard's (and
 * Maestro's) two circles; any other network as its [name].
 */
@Composable
internal fun NetworkMark(key: String?, name: String, k: Float) {
    val density = LocalDensity.current
    fun size(value: Float) = with(density) { (value * k).dp.toSp() }
    when (key) {
        "mastercard", "maestro" -> {
            val circle = (26f * k).dp
            val right = if (key == "mastercard") Color(0xFFF79E1B) else Color(0xFF00A2E5)
            Box(Modifier.size(width = circle * 1.62f, height = circle)) {
                Box(Modifier.size(circle).clip(CircleShape).background(Color(0xFFEB001B)).align(Alignment.CenterStart))
                Box(Modifier.size(circle).clip(CircleShape).background(right.copy(alpha = 0.88f)).align(Alignment.CenterEnd))
            }
        }
        "visa" -> Text("VISA", fontFamily = Geist, fontWeight = FontWeight.Bold, fontStyle = FontStyle.Italic, fontSize = size(22f), color = white(0.95f))
        "troy" -> Text("troy", fontFamily = Geist, fontWeight = FontWeight.Bold, fontSize = size(22f), color = white(0.95f))
        "amex" -> Box(
            Modifier
                .clip(RoundedCornerShape((3f * k).dp))
                .background(Color(0xFF1F72CD))
                .padding(horizontal = (5f * k).dp, vertical = (3f * k).dp),
        ) {
            Text("AMEX", fontFamily = Geist, fontWeight = FontWeight.Bold, fontSize = size(12f), color = white(0.95f))
        }
        else -> Text(key?.let(::cardNetworkName) ?: name, fontFamily = Geist, fontWeight = FontWeight.Bold, fontSize = size(13f), color = white(0.95f))
    }
}

/**
 * A card's badge in lists and headers, as the desktop draws it: a square tile the size and
 * corner of the other tiles, on the bank's colour, with the network's mark in the middle.
 */
@Composable
fun CardTile(colors: CardColors, networkKey: String?, network: String?, size: Dp) {
    val shape = RoundedCornerShape(size * 0.25f)
    Box(
        Modifier
            .size(size)
            .clip(shape)
            .background(cardBrush(colors))
            .border(1.dp, white(0.1f), shape)
            .padding(size * 0.1f),
        contentAlignment = Alignment.Center,
    ) {
        network?.let { Box(Modifier.fitInside()) { NetworkMark(networkKey, it, size.value / 70f) } }
    }
}

/** Lays the content out at its own size, then shrinks it (never grows it) to fit, centred. */
private fun Modifier.fitInside(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(Constraints())
    val width = placeable.width.coerceAtLeast(1)
    val height = placeable.height.coerceAtLeast(1)
    var scale = 1f
    if (constraints.hasBoundedWidth) scale = minOf(scale, constraints.maxWidth.toFloat() / width)
    if (constraints.hasBoundedHeight) scale = minOf(scale, constraints.maxHeight.toFloat() / height)
    val w = (width * scale).roundToInt()
    val h = (height * scale).roundToInt()
    layout(w, h) {
        placeable.placeWithLayer((w - placeable.width) / 2, (h - placeable.height) / 2) {
            scaleX = scale
            scaleY = scale
        }
    }
}
