package dev.xacnio.keycove.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import dev.xacnio.keycove.ui.GlassAlertDialog as AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.AddProfileDialog
import dev.xacnio.keycove.ui.KcField
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.ProfileColors
import dev.xacnio.keycove.ui.ProfileDot
import dev.xacnio.keycove.ui.QuietButton
import uniffi.keycove_mobile.ProfileInfo

/**
 * Settings › Profiles: the separate vaults on this phone, the open one marked. A tap on one
 * offers switching to it, its name, its colour and removing it; Add profile makes a new one
 * and runs its setup.
 */
@Composable
internal fun ColumnScope.ProfilesPage(toast: (String) -> Unit) {
    val list by Profiles.list.collectAsState()
    var editing by remember { mutableStateOf<ProfileInfo?>(null) }
    var adding by remember { mutableStateOf(false) }
    PageIntro(stringResource(R.string.profiles_text))
    SettingsGroup(null) {
        list.forEachIndexed { index, profile ->
            if (index > 0) RowDivider()
            SettingRow(
                profile.name,
                subtitle = if (profile.active) stringResource(R.string.profile_active) else null,
                onClick = { editing = profile },
                trailing = {
                    ProfileDot(profile, 12.dp)
                    Chevron()
                },
            )
        }
    }
    SettingsGroup(null) {
        SettingRow(stringResource(R.string.profile_add), icon = Icons.Outlined.Add, onClick = { adding = true })
    }
    editing?.let { shown ->
        // Read again from the list, so a rename or colour shows at once.
        val profile = list.firstOrNull { it.id == shown.id } ?: return@let
        ProfileDialog(profile, toast) { editing = null }
    }
    if (adding) AddProfileDialog { adding = false }
}

/** One profile: switch to it, rename it, its colour, and remove it (asked first). */
@Composable
private fun ProfileDialog(profile: ProfileInfo, toast: (String) -> Unit, onClose: () -> Unit) {
    var name by remember(profile.id) { mutableStateOf(profile.name) }
    var error by remember { mutableStateOf<String?>(null) }
    var removing by remember { mutableStateOf(false) }
    var blocked by remember { mutableStateOf(false) }
    val removable = !profile.active && profile.id != Profiles.FIRST
    fun save() {
        if (name.trim() != profile.name) {
            val failed = Profiles.rename(profile.id, name.trim())
            if (failed != null) {
                error = failed
                return
            }
        }
        onClose()
    }
    if (removing) {
        AlertDialog(
            onDismissRequest = { removing = false },
            containerColor = Palette.Surface,
            title = { Text(stringResource(R.string.profile_remove)) },
            text = { Text(stringResource(R.string.profile_remove_text, profile.name), color = Palette.Dim) },
            confirmButton = {
                QuietButton(stringResource(R.string.profile_remove), {
                    removing = false
                    Profiles.remove(profile.id) { failed -> if (failed != null) toast(failed) else onClose() }
                }, color = Palette.Danger)
            },
            dismissButton = { QuietButton(stringResource(R.string.cancel), { removing = false }, color = Palette.Dim) },
        )
        return
    }
    AlertDialog(
        onDismissRequest = onClose,
        containerColor = Palette.Surface,
        icon = { ProfileDot(profile, 18.dp) },
        title = { Text(profile.name) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (profile.active) {
                    Text(stringResource(R.string.profile_active), color = Palette.AccentText, style = MaterialTheme.typography.labelLarge)
                } else {
                    QuietButton(stringResource(R.string.profile_switch_to, profile.name), {
                        onClose()
                        Profiles.switchTo(profile.id) { failed -> if (!failed.isNullOrEmpty()) toast(failed) }
                    }, Modifier.fillMaxWidth())
                }
                KcField(
                    name, { name = it; error = null }, stringResource(R.string.profile_rename),
                    imeAction = ImeAction.Done, onDone = ::save, error = error,
                )
                Text(stringResource(R.string.profile_color), color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
                ProfileColors(profile.color) { color -> Profiles.setColor(profile.id, color)?.let(toast) }
                QuietButton(stringResource(R.string.profile_remove), {
                    if (removable) removing = true else blocked = true
                }, Modifier.fillMaxWidth(), color = Palette.Danger)
                if (blocked) Text(stringResource(R.string.profile_remove_blocked), color = Palette.Dim, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.save), ::save) },
        dismissButton = { QuietButton(stringResource(R.string.cancel), onClose, color = Palette.Dim) },
    )
}
