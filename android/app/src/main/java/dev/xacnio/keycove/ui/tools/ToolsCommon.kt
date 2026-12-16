package dev.xacnio.keycove.ui.tools

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.ui.FieldShape
import dev.xacnio.keycove.ui.GeistMono
import dev.xacnio.keycove.ui.Palette

/** The meter colour for a 0 – 4 strength score, as the desktop draws it. */
internal fun scoreColor(score: Int): Color = when {
    score <= 1 -> Palette.Danger
    score == 2 -> Palette.Warn
    else -> Palette.Success
}

/** A thin bar filled to [fraction] (0 – 1). */
@Composable
internal fun Meter(fraction: Float, color: Color, modifier: Modifier = Modifier) {
    Box(
        modifier
            .height(4.dp)
            .clip(RoundedCornerShape(2.dp))
            .background(Palette.Line),
    ) {
        Box(
            Modifier
                .fillMaxHeight()
                .fillMaxWidth(fraction.coerceIn(0f, 1f))
                .clip(RoundedCornerShape(2.dp))
                .background(color),
        )
    }
}

/** A pill to pick one of a few values. */
@Composable
internal fun Choice(text: String, selected: Boolean, onClick: () -> Unit, mono: Boolean = false) {
    Box(
        Modifier
            .clip(CircleShape)
            .background(if (selected) Palette.Accent.copy(alpha = 0.22f) else Palette.Field)
            .border(1.dp, if (selected) Palette.Accent.copy(alpha = 0.6f) else Palette.Line, CircleShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            color = if (selected) Palette.Text else Palette.Dim,
            style = MaterialTheme.typography.labelLarge,
            fontFamily = if (mono) GeistMono else null,
        )
    }
}

/** A whole-row switch with a title and an optional hint under it. */
@Composable
internal fun SwitchRow(title: String, checked: Boolean, onChange: (Boolean) -> Unit, hint: String? = null, enabled: Boolean = true) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = enabled) { onChange(!checked) }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, color = if (enabled) Palette.Text else Palette.Mute)
            if (hint != null) Text(hint, color = Palette.Mute, style = MaterialTheme.typography.bodySmall)
        }
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            enabled = enabled,
            colors = SwitchDefaults.colors(
                checkedThumbColor = androidx.compose.ui.graphics.Color.White,
                checkedTrackColor = Palette.Accent,
                uncheckedThumbColor = Palette.Dim,
                uncheckedTrackColor = Palette.Field,
                uncheckedBorderColor = Palette.Line,
            ),
        )
    }
}

/** A line of text in a colour: a result, a warning or an error. */
@Composable
internal fun Note(text: String, color: Color, icon: ImageVector? = null, modifier: Modifier = Modifier) {
    Row(
        modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .background(color.copy(alpha = 0.1f))
            .border(1.dp, color.copy(alpha = 0.3f), FieldShape)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (icon != null) Icon(icon, null, tint = color, modifier = Modifier.size(18.dp))
        Text(text, color = if (color == Palette.Danger) color else Palette.Text, style = MaterialTheme.typography.bodyMedium)
    }
}

/** A thin rule between rows of a panel. */
@Composable
internal fun Rule() {
    Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(1.dp).background(Palette.Line))
}

/** An outlined secondary button with an optional icon. */
@Composable
internal fun SecondaryButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    color: Color = Palette.Text,
    enabled: Boolean = true,
) {
    Row(
        modifier
            .height(48.dp)
            .clip(FieldShape)
            .background(Palette.Field)
            .border(1.dp, Palette.Line, FieldShape)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) Icon(icon, null, tint = if (enabled) color else Palette.Mute, modifier = Modifier.size(18.dp))
        Text(
            text,
            color = if (enabled) color else Palette.Mute,
            style = MaterialTheme.typography.labelLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
