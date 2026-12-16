package app.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import app.keycove.R

object Palette {
    val Background = Color(0xFF0D0D14)
    val Surface = Color(0xFF161621)
    val Field = Color(0xFF1B1B27)
    val Raised = Color(0xFF20202D)
    val Line = Color(0xFF282838)
    val Text = Color(0xFFF0F0F5)
    val Dim = Color(0xFFACACC0)
    val Mute = Color(0xFF77778E)
    val Accent = Color(0xFF7262FF)
    val AccentEnd = Color(0xFF9B6BFF)
    val AccentText = Color(0xFFB0A6FF)
    val Success = Color(0xFF3DD68C)
    val Warn = Color(0xFFF5B83D)
    val Danger = Color(0xFFF2555A)
}

val Geist = FontFamily(
    Font(R.font.geist_regular, FontWeight.Normal),
    Font(R.font.geist_medium, FontWeight.Medium),
    Font(R.font.geist_semibold, FontWeight.SemiBold),
    Font(R.font.geist_bold, FontWeight.Bold),
)

val GeistMono = FontFamily(Font(R.font.geist_mono_medium, FontWeight.Medium))

private val base = Typography()

private fun TextStyle.geist() = copy(fontFamily = Geist)

private val typography = Typography(
    displayLarge = base.displayLarge.geist(),
    displayMedium = base.displayMedium.geist(),
    displaySmall = base.displaySmall.geist(),
    headlineLarge = base.headlineLarge.geist().copy(fontWeight = FontWeight.SemiBold),
    headlineMedium = base.headlineMedium.geist().copy(fontWeight = FontWeight.SemiBold),
    headlineSmall = base.headlineSmall.geist().copy(fontWeight = FontWeight.SemiBold, fontSize = 22.sp),
    titleLarge = base.titleLarge.geist().copy(fontWeight = FontWeight.SemiBold),
    titleMedium = base.titleMedium.geist().copy(fontWeight = FontWeight.SemiBold),
    titleSmall = base.titleSmall.geist().copy(fontWeight = FontWeight.Medium),
    bodyLarge = base.bodyLarge.geist(),
    bodyMedium = base.bodyMedium.geist(),
    bodySmall = base.bodySmall.geist(),
    labelLarge = base.labelLarge.geist().copy(fontWeight = FontWeight.SemiBold),
    labelMedium = base.labelMedium.geist(),
    labelSmall = base.labelSmall.geist(),
)

private val colors = darkColorScheme(
    primary = Palette.Accent,
    onPrimary = Color.White,
    primaryContainer = Color(0xFF2A2745),
    onPrimaryContainer = Palette.Text,
    secondary = Palette.AccentText,
    onSecondary = Color.White,
    secondaryContainer = Color(0xFF2A2745),
    onSecondaryContainer = Palette.Text,
    background = Palette.Background,
    onBackground = Palette.Text,
    surface = Palette.Surface,
    onSurface = Palette.Text,
    surfaceVariant = Palette.Field,
    onSurfaceVariant = Palette.Dim,
    surfaceContainerLowest = Palette.Background,
    surfaceContainerLow = Palette.Surface,
    surfaceContainer = Palette.Surface,
    surfaceContainerHigh = Palette.Field,
    surfaceContainerHighest = Palette.Raised,
    outline = Palette.Line,
    outlineVariant = Palette.Line,
    error = Palette.Danger,
    onError = Color.White,
)

@Composable
fun KeycoveTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = colors, typography = typography, content = content)
}

/** The window background: dark, with the accent glowing softly from the top. */
@Composable
fun Backdrop(modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    Box(
        modifier
            .fillMaxSize()
            .background(Palette.Background)
            .drawBehind {
                drawRect(
                    Brush.radialGradient(
                        listOf(Palette.Accent.copy(alpha = 0.22f), Color.Transparent),
                        center = Offset(size.width * 0.85f, 0f),
                        radius = size.width * 0.9f,
                    ),
                )
                drawRect(
                    Brush.radialGradient(
                        listOf(Color(0xFF2E9BFF).copy(alpha = 0.10f), Color.Transparent),
                        center = Offset(0f, size.height * 0.35f),
                        radius = size.width * 0.8f,
                    ),
                )
            },
    ) {
        CompositionLocalProvider(LocalContentColor provides Palette.Text) { content() }
    }
}

val AccentBrush = Brush.linearGradient(listOf(Palette.Accent, Palette.AccentEnd))
