package dev.xacnio.keycove.ui.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import dev.xacnio.keycove.ui.TextLift
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.CardShape
import dev.xacnio.keycove.ui.LocalBarRoom
import dev.xacnio.keycove.ui.Palette
import dev.xacnio.keycove.ui.Panel
import dev.xacnio.keycove.ui.SectionLabel

/** The colours of the settings categories, one each, the same on the home and in its pages. */
object Hue {
    val Autofill = Color(0xFF2E9BFF)
    val Security = Color(0xFF22C55E)
    val Sync = Color(0xFF06B6D4)
    val Appearance = Color(0xFFEC4899)
    val Tools = Color(0xFFF59E0B)
    val Language = Color(0xFF8B5CF6)
    val About = Color(0xFF77778E)
}

/**
 * A settings page: back, title, and its groups scrolling under them. Without [scroll] the page
 * fills the rest of the screen and scrolls its own list (a LazyColumn given `weight(1f)`), which
 * also keeps clear of the floating bar ([LocalBarRoom]).
 */
@Composable
internal fun SettingsPage(title: String, onBack: (() -> Unit)?, scroll: Boolean = true, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            // A tab of the floating bar has no way back, only the bar.
            if (onBack != null) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
            } else {
                Spacer(Modifier.width(16.dp))
            }
            Text(title, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (!scroll) {
            Column(
                Modifier.fillMaxWidth().weight(1f).padding(start = 20.dp, end = 20.dp, top = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
            return@Column
        }
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            content()
            Box(Modifier.height(24.dp + LocalBarRoom.current))
        }
    }
}

/** The plain words at the top of a page: what it is for. */
@Composable
internal fun PageIntro(text: String) {
    Text(text, color = Palette.Dim, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift), modifier = Modifier.padding(horizontal = 4.dp))
}

/** A labelled panel of rows, with an optional note under it. */
@Composable
internal fun SettingsGroup(label: String?, note: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        if (label != null) SectionLabel(label)
        Panel(content = content)
        if (note != null) Note(note)
    }
}

/** The red group at the bottom of the home, apart from the rest. */
@Composable
internal fun DangerGroup(label: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().padding(top = 12.dp)) {
        Text(
            label.uppercase(java.util.Locale.getDefault()),
            modifier = Modifier.padding(start = 4.dp, bottom = 8.dp, top = 4.dp),
            color = Palette.Danger,
            style = MaterialTheme.typography.labelSmall,
            letterSpacing = 1.sp,
        )
        Column(
            Modifier
                .fillMaxWidth()
                .clip(CardShape)
                .background(Palette.Danger.copy(alpha = 0.07f))
                .border(1.dp, Palette.Danger.copy(alpha = 0.35f), CardShape),
            content = content,
        )
    }
}

@Composable
internal fun Note(text: String, color: Color = Palette.Dim) {
    Text(text, color = color, style = MaterialTheme.typography.bodySmall.copy(shadow = TextLift), modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp))
}

/**
 * The row's icon, plain and quiet: one tone for every row, so the titles lead, and large enough
 * to find a row by. Only the danger zone keeps its red. [size] is the column the icon sits in.
 */
@Composable
internal fun IconBadge(icon: ImageVector, color: Color, size: Dp = 28.dp, solid: Boolean = false) {
    Box(Modifier.size(size), contentAlignment = Alignment.Center) {
        Icon(icon, null, tint = if (color == Palette.Danger) Palette.Danger else Palette.Dim, modifier = Modifier.size(size))
    }
}

/**
 * The one row of every settings page: an icon badge, a title, a line or two under it, and on the
 * right a switch, a value, a status or a chevron.
 */
@Composable
internal fun SettingRow(
    title: String,
    subtitle: String? = null,
    icon: ImageVector? = null,
    tint: Color = Palette.Dim,
    titleColor: Color = Palette.Text,
    detail: String? = null,
    detailColor: Color = Palette.Mute,
    solid: Boolean = false,
    badge: Dp = 28.dp,
    subtitleLines: Int = 2,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .then(if (onClick != null) Modifier.clickable(enabled = enabled, onClick = onClick) else Modifier)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (icon != null) IconBadge(icon, tint, badge, solid)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = if (enabled) titleColor else Palette.Mute)
            if (subtitle != null) {
                Text(subtitle, color = Palette.Dim, style = MaterialTheme.typography.bodySmall, maxLines = subtitleLines, overflow = TextOverflow.Ellipsis)
            }
            if (detail != null) Text(detail, color = detailColor, style = MaterialTheme.typography.bodySmall)
        }
        trailing?.invoke()
    }
}

@Composable
internal fun SwitchSettingRow(
    title: String,
    checked: Boolean,
    icon: ImageVector?,
    tint: Color,
    subtitle: String? = null,
    onChange: (Boolean) -> Unit,
) {
    SettingRow(title, subtitle, icon, tint, onClick = { onChange(!checked) }) {
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            colors = SwitchDefaults.colors(checkedTrackColor = Palette.Accent, checkedThumbColor = Color.White),
        )
    }
}

@Composable
internal fun Chevron() {
    Icon(Icons.Outlined.ChevronRight, null, tint = Palette.Mute)
}

@Composable
internal fun Spinner() {
    CircularProgressIndicator(Modifier.size(20.dp), color = Palette.AccentText, strokeWidth = 2.dp)
}

/** On / Off with a dot, then a chevron: for parts switched in Android's own settings. */
@Composable
internal fun StatusTrailing(on: Boolean, chevron: Boolean = true) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(if (on) Palette.Success else Palette.Mute))
        Text(
            stringResource(if (on) R.string.on else R.string.off),
            color = if (on) Palette.Success else Palette.Mute,
            style = MaterialTheme.typography.labelMedium,
        )
        if (chevron) Chevron()
    }
}

/** Between rows, starting under the text so the badges stand in a column. */
@Composable
internal fun RowDivider(inset: Dp = 58.dp) {
    HorizontalDivider(color = Palette.Line, modifier = Modifier.padding(start = inset))
}
