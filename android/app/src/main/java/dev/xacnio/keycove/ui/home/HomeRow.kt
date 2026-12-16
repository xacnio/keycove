package dev.xacnio.keycove.ui.home

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Clipboard
import dev.xacnio.keycove.ui.CountdownRing
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.ItemRow
import dev.xacnio.keycove.ui.Palette
import kotlinx.coroutines.delay
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.totpCode

/** What a home row asks of the list around it. */
class RowActions(
    val open: (Item) -> Unit,
    val favorite: (Item) -> Unit,
    val trash: (Item) -> Unit,
    val toast: (String) -> Unit,
)

/**
 * A list row on home: tap opens it, swipe right toggles the star, swipe left moves it to the
 * trash, a long press offers copying and the same actions. [codes] shows the live one-time
 * code at the end, as the desktop's Authenticator page does.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeRow(item: Item, actions: RowActions, codes: Boolean) {
    var menu by remember { mutableStateOf(false) }
    // A swipe can be confirmed more than once while it settles; act once.
    var acted by remember { mutableLongStateOf(0L) }
    val state = rememberSwipeToDismissBoxState(
        confirmValueChange = { value ->
            val now = System.currentTimeMillis()
            if (value != SwipeToDismissBoxValue.Settled && now - acted > 600) {
                acted = now
                when (value) {
                    SwipeToDismissBoxValue.StartToEnd -> actions.favorite(item)
                    SwipeToDismissBoxValue.EndToStart -> actions.trash(item)
                    else -> {}
                }
            }
            false
        },
        positionalThreshold = { distance -> distance * 0.35f },
    )
    SwipeToDismissBox(
        state = state,
        backgroundContent = { SwipeBackground(state.dismissDirection, item.favorite) },
        modifier = Modifier.clip(RoundedCornerShape(14.dp)),
    ) {
        Box {
            ItemRow(
                item,
                trailing = if (codes && item.hasTotp) {
                    { LiveCode(item.id) }
                } else {
                    null
                },
                onLongClick = { menu = true },
            ) { actions.open(item) }
            RowMenu(item, menu, { menu = false }, actions)
        }
    }
}

@Composable
private fun SwipeBackground(direction: SwipeToDismissBoxValue, favorite: Boolean) {
    val (color, icon, alignment) = when (direction) {
        SwipeToDismissBoxValue.StartToEnd -> Triple(FavoriteColor, if (favorite) Icons.Outlined.StarOutline else Icons.Outlined.Star, Alignment.CenterStart)
        SwipeToDismissBoxValue.EndToStart -> Triple(Palette.Danger, Icons.Outlined.Delete, Alignment.CenterEnd)
        SwipeToDismissBoxValue.Settled -> return
    }
    Box(
        Modifier.fillMaxSize().clip(RoundedCornerShape(14.dp)).background(color.copy(alpha = 0.22f)).padding(horizontal = 24.dp),
        contentAlignment = alignment,
    ) {
        Icon(icon, null, tint = color)
    }
}

@Composable
private fun RowMenu(item: Item, expanded: Boolean, onDismiss: () -> Unit, actions: RowActions) {
    val context = LocalContext.current
    val info = Kinds.of(item.kind)
    val nothing = stringResource(R.string.home_nothing_to_copy)
    val usernameLabel = stringResource(R.string.home_copy_username)
    val passwordLabel = stringResource(R.string.home_copy_password)
    val codeLabel = stringResource(R.string.home_copy_code)
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismiss,
        offset = DpOffset(56.dp, 0.dp),
        containerColor = Palette.Raised,
        shape = RoundedCornerShape(14.dp),
    ) {
        var any = false
        if (info?.usesUsername == true) {
            any = true
            MenuRow(Icons.Outlined.Person, usernameLabel) {
                onDismiss()
                copyCredential(context, item, usernameLabel, nothing, actions.toast) { it.username to false }
            }
        }
        if (info?.usesPassword == true) {
            any = true
            MenuRow(Icons.Outlined.Key, passwordLabel) {
                onDismiss()
                copyCredential(context, item, passwordLabel, nothing, actions.toast) { it.password to true }
            }
        }
        if (item.hasTotp) {
            any = true
            MenuRow(Icons.Outlined.Schedule, codeLabel) {
                onDismiss()
                copyCredential(context, item, codeLabel, nothing, actions.toast) { it.totp.orEmpty() to true }
            }
        }
        if (any) HorizontalDivider(color = Palette.Line)
        MenuRow(
            if (item.favorite) Icons.Outlined.StarOutline else Icons.Outlined.Star,
            stringResource(if (item.favorite) R.string.home_unfavorite else R.string.home_add_favorite),
            tint = FavoriteColor,
        ) {
            onDismiss()
            actions.favorite(item)
        }
        MenuRow(Icons.Outlined.Delete, stringResource(R.string.move_to_trash), tint = Palette.Danger, color = Palette.Danger) {
            onDismiss()
            actions.trash(item)
        }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, tint: Color = Palette.Dim, color: Color = Palette.Text, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label, color = color, style = MaterialTheme.typography.bodyLarge) },
        leadingIcon = { Icon(icon, null, tint = tint) },
        onClick = onClick,
    )
}

/** Copies one of the item's secrets; using it counts as use, so it rises in "Recently used". */
private fun copyCredential(
    context: Context,
    item: Item,
    label: String,
    nothing: String,
    toast: (String) -> Unit,
    pick: (uniffi.keycove_mobile.Credentials) -> Pair<String, Boolean>,
) {
    try {
        val (value, secret) = pick(credentials(item.id, true))
        if (value.isEmpty()) {
            toast(nothing)
        } else {
            Clipboard.copy(context, label, value, secret)
        }
        Session.reload(quiet = true)
    } catch (failed: KeycoveException) {
        toast(failed.message.orEmpty())
    }
}

/** The current one-time code with its countdown; tap to copy. */
@Composable
private fun LiveCode(id: String) {
    val context = LocalContext.current
    var code by remember(id) { mutableStateOf<uniffi.keycove_mobile.TotpCode?>(null) }
    LaunchedEffect(id) {
        while (true) {
            code = try {
                totpCode(id)
            } catch (_: KeycoveException) {
                null
            }
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }
    val current = code ?: return
    val label = stringResource(R.string.one_time_code)
    Row(
        Modifier
            .clip(RoundedCornerShape(10.dp))
            .clickable { Clipboard.copy(context, label, current.code, true) }
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val low = current.remaining <= 5u
        Text(
            current.code.chunked(if (current.code.length == 8) 4 else 3).joinToString(" "),
            fontFamily = GeistMono,
            fontWeight = FontWeight.Medium,
            fontSize = 17.sp,
            color = if (low) Palette.Danger else Palette.Text,
        )
        CountdownRing(current.remaining.toInt().toFloat() / current.period.toInt().coerceAtLeast(1), low, size = 18.dp)
        Icon(Icons.Outlined.ContentCopy, null, tint = Palette.Mute, modifier = Modifier.size(14.dp))
    }
}
