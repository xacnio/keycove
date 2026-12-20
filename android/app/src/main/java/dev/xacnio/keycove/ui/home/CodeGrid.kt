package dev.xacnio.keycove.ui.home

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.CountdownRing
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.glass
import kotlinx.coroutines.delay
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.TotpCode
import uniffi.keycove_mobile.totpCode
import uniffi.keycove_mobile.groupCode

/**
 * One authenticator in the Authenticator category's grid: who it is, a star, the live code big
 * enough to read at a glance and its countdown. A tap copies the code (a check shows for a
 * moment); a long press or the chevron opens the item. Every line keeps its height, title and
 * subtitle one line each, so the cards of a row line up.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CodeCard(item: Item, actions: RowActions, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val shape = RoundedCornerShape(16.dp)
    val label = stringResource(R.string.one_time_code)
    var code by remember(item.id) { mutableStateOf<TotpCode?>(null) }
    // When the code was last copied; the check shows until 1.2 s after.
    var copiedAt by remember { mutableLongStateOf(0L) }
    LaunchedEffect(item.id) {
        while (true) {
            code = try {
                totpCode(item.id)
            } catch (_: KeycoveException) {
                null
            }
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    LaunchedEffect(copiedAt) {
        if (copiedAt != 0L) {
            delay(1200)
            copiedAt = 0L
        }
    }
    val copy = {
        val value = code?.code
        if (!value.isNullOrEmpty()) {
            Clipboard.copy(context, label, value, true)
            Session.recordUse(item.id)
            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            copiedAt = System.currentTimeMillis()
        }
    }
    Column(
        modifier
            .fillMaxWidth()
            .heightIn(min = 124.dp)
            .glass(shape)
            .combinedClickable(
                onClickLabel = stringResource(R.string.home_copy_code),
                onClick = copy,
                onLongClickLabel = stringResource(R.string.codes_open_details),
                onLongClick = { actions.open(item) },
            )
            .padding(12.dp),
    ) {
        Row(Modifier.heightIn(min = 30.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ItemBadge(item, 28.dp)
            Text(
                item.title.ifBlank { stringResource(R.string.untitled) },
                fontWeight = FontWeight.SemiBold,
                fontSize = 14.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(
                if (item.favorite) Icons.Outlined.Star else Icons.Outlined.StarOutline,
                stringResource(if (item.favorite) R.string.home_unfavorite else R.string.home_add_favorite),
                tint = if (item.favorite) FavoriteColor else Palette.Mute,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { actions.favorite(item) }.padding(4.dp).size(18.dp),
            )
        }
        Row(Modifier.heightIn(min = 26.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                // A space when there is none, so the line keeps its height.
                item.subtitle.ifBlank { " " },
                color = Palette.Mute,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(
                Icons.Outlined.ChevronRight,
                stringResource(R.string.codes_open_details),
                tint = Palette.Mute,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { actions.open(item) }.padding(3.dp).size(18.dp),
            )
        }
        Spacer(Modifier.height(12.dp))
        val current = code
        val low = current != null && current.remaining.toInt() <= 5
        Row(Modifier.heightIn(min = 34.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                // The line's height before the first code arrives.
                Text("000 000", fontFamily = GeistMono, fontSize = 24.sp, maxLines = 1, modifier = Modifier.alpha(0f))
                if (copiedAt != 0L) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(20.dp))
                        Text(stringResource(R.string.copied), color = Palette.Success, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1)
                    }
                } else if (current != null) {
                    val eight = current.code.length > 6
                    Text(
                        groupCode(current.code),
                        fontFamily = GeistMono,
                        fontWeight = FontWeight.Medium,
                        // Eight digits take a size down to keep to one line on a narrow card.
                        fontSize = if (eight) 19.sp else 24.sp,
                        color = if (low) Palette.Danger else Palette.Text,
                        maxLines = 1,
                        softWrap = false,
                    )
                }
            }
            if (current != null) CountdownRing(current.period.toInt(), low, size = 24.dp)
        }
    }
}
