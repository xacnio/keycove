package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ExpandMore
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import dev.xacnio.keycove.ui.GlassDropdownMenu as DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.R
import uniffi.keycove_mobile.ProfileInfo
import uniffi.keycove_mobile.profileColors

/** A profile's colour as a small round mark. */
@Composable
fun ProfileDot(profile: ProfileInfo, size: Dp = 10.dp) {
    Box(Modifier.size(size).clip(CircleShape).background(Profiles.colorOf(profile)))
}

/**
 * Which profile is open (its colour and name) as a small pill, shown only while there is more
 * than one; a tap lists the profiles to switch to, and Add profile.
 */
@Composable
fun ProfileSwitcher(modifier: Modifier = Modifier) {
    val list by Profiles.list.collectAsState()
    val active by Profiles.active.collectAsState()
    val current = active ?: return
    if (list.size < 2) return
    var open by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }
    Box(modifier) {
        Row(
            Modifier
                .heightIn(min = 36.dp)
                .widthIn(max = 220.dp)
                .glass(CircleShape)
                .clickable(onClickLabel = stringResource(R.string.profile_switch)) { open = true }
                .padding(start = 12.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            ProfileDot(current)
            Text(
                current.name,
                color = Palette.Text,
                style = MaterialTheme.typography.labelLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Icon(Icons.Outlined.ExpandMore, null, tint = Palette.Dim, modifier = Modifier.size(18.dp))
        }
        ProfileMenu(open, { open = false }, onAdd = { adding = true })
    }
    if (adding) AddProfileDialog { adding = false }
}

/** The profiles to switch to (the open one checked), then Add profile. */
@Composable
fun ProfileMenu(expanded: Boolean, onDismiss: () -> Unit, onAdd: () -> Unit) {
    val list by Profiles.list.collectAsState()
    val context = LocalContext.current
    val toast = rememberToast(context)
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss, containerColor = Palette.Raised) {
        list.forEach { profile ->
            DropdownMenuItem(
                text = { Text(profile.name, color = Palette.Text, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                leadingIcon = { ProfileDot(profile, 12.dp) },
                trailingIcon = { if (profile.active) Icon(Icons.Outlined.Check, stringResource(R.string.profile_active), tint = Palette.AccentText) },
                onClick = {
                    onDismiss()
                    if (!profile.active) Profiles.switchTo(profile.id) { error -> if (!error.isNullOrEmpty()) toast(error) }
                },
            )
        }
        HorizontalDivider(color = Palette.Line)
        DropdownMenuItem(
            text = { Text(stringResource(R.string.profile_add), color = Palette.Text) },
            leadingIcon = { Icon(Icons.Outlined.Add, null, tint = Palette.Dim) },
            onClick = {
                onDismiss()
                onAdd()
            },
        )
    }
}

/**
 * Asks a new profile's name, makes it and switches to it: its setup follows (with a way back
 * to the profile it came from).
 */
@Composable
fun AddProfileDialog(onClose: () -> Unit) {
    var name by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun add() {
        if (name.isBlank() || busy) return
        busy = true
        Profiles.add(name.trim()) { failed ->
            busy = false
            if (failed.isNullOrEmpty()) onClose() else error = failed
        }
    }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.profile_add)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(stringResource(R.string.profiles_text), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
                KcField(
                    name, { name = it; error = null }, stringResource(R.string.profile_new_name),
                    imeAction = ImeAction.Done, onDone = ::add, error = error,
                )
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.profile_add), ::add) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}

/** The colours a profile can take, as round swatches; the chosen one ringed. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProfileColors(selected: UInt, onPick: (UInt) -> Unit) {
    val colors = remember { profileColors() }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        colors.forEach { color ->
            val on = color == selected
            Box(
                Modifier
                    .size(34.dp)
                    .clip(CircleShape)
                    .border(2.dp, if (on) Palette.Text else Color.Transparent, CircleShape)
                    .clickable { onPick(color) }
                    .padding(4.dp)
                    .clip(CircleShape)
                    .background(Color(0xFF000000.toInt() or color.toInt())),
                contentAlignment = Alignment.Center,
            ) {
                if (on) Icon(Icons.Outlined.Check, null, tint = Color.White, modifier = Modifier.size(16.dp))
            }
        }
    }
}

/**
 * Under a new profile's setup: the way back to the profile it was added from (the empty new one
 * is removed). With no profile to go back to, nothing.
 */
@Composable
fun CancelSetupButton(modifier: Modifier = Modifier) {
    val target by Profiles.setupBack.collectAsState()
    val back = target ?: return
    QuietButton(stringResource(R.string.profile_cancel_setup, back.name), { Profiles.cancelSetup() }, modifier, color = Palette.Dim)
}
