// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.ui.item.ItemDetail
import dev.xacnio.keycove.ui.item.ItemEditor
import dev.xacnio.keycove.ui.item.PasswordGeneratorSheet

/** [onTag] opens the list of a tapped tag. */
@Composable
fun ItemDetailScreen(id: String, onBack: () -> Unit, onEdit: () -> Unit, onTag: (String) -> Unit = {}) = ItemDetail(id, onBack, onEdit, onTag)

/** [id] null adds a [kind]; from a tag list it carries [tag]. [onDone] gets null on back-out. */
@Composable
fun EditItemScreen(id: String?, kind: String?, tag: String? = null, favorite: Boolean = false, onDone: (String?) -> Unit) =
    ItemEditor(id, kind, onDone, tag = tag, favorite = favorite)

/** Another account for a site already kept. */
@Composable
fun NewSiteLoginScreen(site: String, onDone: (String?) -> Unit) = ItemEditor(null, "login", onDone, site)

/** The floating tab's "Add login for <site>". */
@Composable
fun NewLoginScreen(preset: uniffi.keycove_mobile.ItemInput, onDone: (String?) -> Unit) = ItemEditor(null, "login", onDone, preset = preset)

@Composable
fun EditLoginScreen(id: String?, onDone: (String?) -> Unit) = ItemEditor(id, if (id == null) "login" else null, onDone)

@Composable
fun GeneratorDialog(onDismiss: () -> Unit, onUse: (String) -> Unit) = PasswordGeneratorSheet(onDismiss, onUse)

@Composable
fun SwitchRow(label: String, checked: Boolean, subtitle: String? = null, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable { onChange(!checked) }.padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge)
            if (subtitle != null) Text(subtitle, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            colors = SwitchDefaults.colors(checkedTrackColor = Palette.Accent, checkedThumbColor = Color.White),
        )
    }
}

@Composable
fun SmallIcon(icon: ImageVector) {
    Icon(icon, null, tint = Palette.Dim, modifier = Modifier.size(20.dp))
}
