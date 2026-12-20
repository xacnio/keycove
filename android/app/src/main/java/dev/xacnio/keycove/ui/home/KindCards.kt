package dev.xacnio.keycove.ui.home

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.AccentBrush
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.SectionLabel
import dev.xacnio.keycove.ui.glass
import java.util.Locale
import uniffi.keycove_mobile.KindInfo

/**
 * Every kind a new item can be as the desktop's cover cards, everyday ones first, then a
 * "Technical" group. [first] leads its group (the list being looked at), [selected] is marked
 * (the editor's current kind).
 */
@Composable
fun KindGrid(onPick: (String) -> Unit, first: String? = null, selected: String? = null, withFiles: Boolean = false, hiding: Boolean = false) {
    // With [hiding], the kinds the person hid (synced with the look) are left out, each on its own;
    // the list being looked at stays.
    fun shown(kind: String) = !hiding || kind == first || !dev.xacnio.keycove.Look.kindHidden(kind)
    val addable = Kinds.all.filter { it.addable && shown(it.kind) }
    // A file item is picked from storage, not typed: offered when adding, never as an editor's kind.
    val file = Kinds.of("document").takeIf { withFiles && shown("document") }
    val everyday = (addable.filter { !it.technical } + listOfNotNull(file)).sortedBy { if (it.kind == first) 0 else 1 }
    val technical = addable.filter { it.technical }.sortedBy { if (it.kind == first) 0 else 1 }
    SectionLabel(stringResource(R.string.home_everyday))
    KindCards(everyday, selected, onPick)
    if (technical.isNotEmpty()) {
        SectionLabel(stringResource(R.string.home_technical), Modifier.padding(top = 18.dp))
        KindCards(technical, selected, onPick)
    }
}

/**
 * Two cards a row on a phone; one, full width, on a narrow screen or under a large system font
 * (so the name and the blurb keep their room); three on a tablet.
 */
@Composable
private fun kindColumns(): Int {
    val width = LocalConfiguration.current.screenWidthDp
    val columns = when {
        width < 360 -> 1
        width < 600 -> 2
        else -> 3
    }
    return if (LocalDensity.current.fontScale >= 1.3f) (columns - 1).coerceAtLeast(1) else columns
}

/** [kinds] as cards in rows; every card in a row is as tall as the tallest. Not lazy, to sit in a scrolling sheet. */
@Composable
private fun KindCards(kinds: List<KindInfo>, selected: String?, onPick: (String) -> Unit) {
    val columns = kindColumns()
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        kinds.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { kind ->
                    KindCard(kind, kind.kind == selected, { onPick(kind.kind) }, Modifier.weight(1f).fillMaxHeight())
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

private val KindCardShape = RoundedCornerShape(12.dp)
private val IllustrationSize = 46.dp

/**
 * One kind as the desktop's cover card: dark glass with a faint accent glow strongest at the
 * right edge, the kind's illustration large on the right, its name in bold caps bottom-left and
 * what it is for under it. The text stops short of the illustration, so the two never meet. A
 * [selected] card (the editor's current kind) has an accent edge and a check.
 */
@Composable
fun KindCard(kind: KindInfo, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val accent = Palette.Accent
    val blurb = kindBlurb(kind.kind)
    val name = kind.short.ifBlank { kind.name }
    Box(
        modifier
            .heightIn(min = 92.dp)
            .glass(KindCardShape)
            .background(
                Brush.horizontalGradient(
                    0.5f to accent.copy(alpha = 0f),
                    1f to accent.copy(alpha = if (selected) 0.26f else 0.15f),
                ),
            )
            .then(if (selected) Modifier.border(1.dp, accent.copy(alpha = 0.75f), KindCardShape) else Modifier)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { this.selected = selected }
            .padding(start = 14.dp, end = 14.dp, top = 12.dp, bottom = 12.dp),
    ) {
        Column(
            Modifier
                .align(Alignment.BottomStart)
                .fillMaxWidth()
                // Clear of the illustration and a gap.
                .padding(end = IllustrationSize + 10.dp, top = if (selected) 22.dp else 0.dp),
        ) {
            FitLine(name.uppercase(Locale.getDefault()))
            if (blurb != null) {
                Text(
                    blurb,
                    color = Palette.Mute,
                    style = MaterialTheme.typography.bodySmall,
                    fontSize = 11.sp,
                    lineHeight = 14.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 3.dp),
                )
            }
        }
        Icon(
            painterResource(kindIllustration(kind.kind)),
            null,
            tint = Palette.AccentText,
            modifier = Modifier.align(Alignment.CenterEnd).size(IllustrationSize),
        )
        if (selected) {
            Box(
                Modifier
                    .align(Alignment.TopStart)
                    .size(18.dp)
                    .background(AccentBrush, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Outlined.Check, null, tint = Color.White, modifier = Modifier.size(12.dp))
            }
        }
    }
}

/**
 * A kind's name on one line in bold caps, 15sp like the desktop's; a name too wide for the card
 * (a long word under a large system font) steps down just enough to fit, then ellipsizes.
 */
@Composable
private fun FitLine(text: String) {
    val base = MaterialTheme.typography.titleSmall.copy(color = Palette.Text, fontWeight = FontWeight.Bold, fontSize = 15.sp, letterSpacing = 0.3.sp)
    val measurer = rememberTextMeasurer()
    var laidOut by remember { mutableStateOf<TextLayoutResult?>(null) }
    Layout(
        modifier = Modifier
            .fillMaxWidth()
            .semantics { this.text = AnnotatedString(text) }
            .drawBehind { laidOut?.let { drawText(it) } },
    ) { _, constraints ->
        fun width(size: Float) = measurer.measure(text, base.copy(fontSize = size.sp), maxLines = 1, softWrap = false).size.width
        val available = if (constraints.hasBoundedWidth) constraints.maxWidth else width(base.fontSize.value)
        var size = base.fontSize.value
        while (size > 11f && width(size) > available) size -= 0.5f
        val result = measurer.measure(
            text,
            base.copy(fontSize = size.sp),
            overflow = TextOverflow.Ellipsis,
            maxLines = 1,
            constraints = Constraints(maxWidth = available),
        )
        laidOut = result
        layout(available, result.size.height) {}
    }
}

/** The kind's illustration (the desktop's `assets/illustrations`), drawn in white to be tinted. */
@DrawableRes
fun kindIllustration(kind: String): Int = when (kind) {
    "login" -> R.drawable.illustration_login
    "authenticator" -> R.drawable.illustration_authenticator
    "card" -> R.drawable.illustration_card
    "identity" -> R.drawable.illustration_identity
    "note" -> R.drawable.illustration_note
    "passkey" -> R.drawable.illustration_passkey
    "document" -> R.drawable.illustration_document
    "server" -> R.drawable.illustration_server
    "ssh_key" -> R.drawable.illustration_ssh_key
    "wallet" -> R.drawable.illustration_wallet
    "api_key" -> R.drawable.illustration_api_key
    "license" -> R.drawable.illustration_license
    "wifi" -> R.drawable.illustration_wifi
    "certificate" -> R.drawable.illustration_certificate
    else -> R.drawable.illustration_other
}

/** What the kind is for, in a few words (the desktop's blurbs); none for a passkey. */
@Composable
fun kindBlurb(kind: String): String? = when (kind) {
    "login" -> R.string.kind_blurb_login
    "authenticator" -> R.string.kind_blurb_authenticator
    "card" -> R.string.kind_blurb_card
    "identity" -> R.string.kind_blurb_identity
    "note" -> R.string.kind_blurb_note
    "other" -> R.string.kind_blurb_other
    "document" -> R.string.kind_blurb_document
    "server" -> R.string.kind_blurb_server
    "ssh_key" -> R.string.kind_blurb_ssh_key
    "wallet" -> R.string.kind_blurb_wallet
    "api_key" -> R.string.kind_blurb_api_key
    "license" -> R.string.kind_blurb_license
    "wifi" -> R.string.kind_blurb_wifi
    "certificate" -> R.string.kind_blurb_certificate
    else -> null
}?.let { stringResource(it) }
