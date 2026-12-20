package dev.xacnio.keycove.ui.item

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.rememberToast
import dev.xacnio.keycove.ui.tools.SecondaryButton
import kotlinx.coroutines.launch
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.KeycoveException
import uniffi.keycove_mobile.LinkCandidate
import uniffi.keycove_mobile.linkAuthenticator
import uniffi.keycove_mobile.linkCandidates

/**
 * Linking a standalone authenticator to its login, as on desktop: the code moves into the login
 * and the authenticator goes to the trash. A login offers itself only when a matching
 * authenticator exists, or when asked. [onLinked] gets whether this item went to the trash.
 */
@Composable
internal fun LinkPanel(item: Item, onLinked: (trashed: Boolean) -> Unit) {
    if (item.trashed || (item.kind != "authenticator" && !(item.kind == "login" && !item.hasTotp))) return
    val context = LocalContext.current
    val toast = rememberToast(context)
    val scope = rememberCoroutineScope()
    var candidates by remember(item.id) { mutableStateOf<List<LinkCandidate>>(emptyList()) }
    var open by remember(item.id) { mutableStateOf(false) }
    LaunchedEffect(item.id, item.hasTotp) {
        candidates = runCatching { Session.work { linkCandidates(item.id) } }.getOrDefault(emptyList())
    }
    if (candidates.isEmpty()) return
    val fromLogin = item.kind == "login"
    val suggested = candidates.filter { it.suggested }
    if (fromLogin && suggested.isEmpty() && !open) {
        SecondaryButton(
            stringResource(R.string.lnk_link_authenticator),
            onClick = { open = true },
            modifier = Modifier.fillMaxWidth(),
            icon = Icons.Outlined.Link,
            color = Palette.Dim,
        )
        return
    }
    val shown = if (open || suggested.isEmpty()) candidates else suggested
    val hidden = candidates.size - shown.size
    fun link(other: Item) {
        val (login, authenticator) = if (fromLogin) item.id to other.id else other.id to item.id
        scope.launch {
            try {
                val title = Session.work { linkAuthenticator(login, authenticator) }
                Session.reload()
                toast(context.getString(R.string.lnk_linked, title))
                onLinked(!fromLogin)
            } catch (error: KeycoveException) {
                toast(context.getString(R.string.lnk_failed, error.message.orEmpty()))
            }
        }
    }
    Panel {
        Row(
            Modifier.padding(start = 14.dp, end = 14.dp, top = 12.dp, bottom = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(Icons.Outlined.Link, null, tint = Palette.Mute, modifier = Modifier.padding(top = 2.dp).size(16.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(if (fromLogin) R.string.lnk_link_authenticator else R.string.lnk_link_login),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    stringResource(if (fromLogin) R.string.lnk_hint_login else R.string.lnk_hint_authenticator),
                    color = Palette.Mute,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        shown.forEach { candidate ->
            val other = candidate.item
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable { link(other) }
                    .padding(horizontal = 14.dp, vertical = 9.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ItemBadge(other, 32.dp)
                Column(Modifier.weight(1f)) {
                    Text(
                        other.title.ifBlank { stringResource(R.string.untitled) },
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (other.subtitle.isNotBlank()) {
                        Text(
                            other.subtitle,
                            color = Palette.Mute,
                            style = MaterialTheme.typography.bodySmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (candidate.suggested) StatusChip(stringResource(R.string.lnk_match), Palette.AccentText, Icons.Outlined.AutoAwesome)
                Text(
                    stringResource(R.string.lnk_link),
                    color = Palette.AccentText,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
        }
        if (hidden > 0) {
            Text(
                stringResource(if (fromLogin) R.string.lnk_all_authenticators else R.string.lnk_all_logins, hidden),
                color = Palette.Dim,
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { open = true }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
            )
        } else {
            androidx.compose.foundation.layout.Spacer(Modifier.size(4.dp))
        }
    }
}
