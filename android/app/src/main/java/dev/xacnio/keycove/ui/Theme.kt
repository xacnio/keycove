package dev.xacnio.keycove.ui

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
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import dev.xacnio.keycove.R
import androidx.compose.foundation.Image
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Look
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

object Palette {
    val Background = Color(0xFF0D0D14)
    val Surface = Color(0xFF161621)
    val Field = Color(0xFF1B1B27)
    val Raised = Color(0xFF20202D)
    val Line = Color(0xFF282838)
    val Text = Color(0xFFF0F0F5)
    val Dim = Color(0xFFACACC0)
    val Mute = Color(0xFF77778E)
    /** The chosen accent ([Look]); reading it in a composable redraws on change. */
    val Accent: Color get() = Look.accent
    val AccentEnd: Color get() = Look.accentEnd
    val AccentText: Color get() = Look.accentText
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

private fun colors() = darkColorScheme(
    primary = Palette.Accent,
    onPrimary = Color.White,
    primaryContainer = Look.container,
    onPrimaryContainer = Palette.Text,
    secondary = Palette.AccentText,
    onSecondary = Color.White,
    secondaryContainer = Look.container,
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
    MaterialTheme(colorScheme = colors(), typography = typography, content = content)
}

/**
 * The window background, as chosen in [Look]: colour clouds over a dark glow from the top left,
 * or a picture under a dark veil so text stays readable.
 */
@Composable
fun Backdrop(modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    val wallpaper = Look.wallpaper
    val version = Look.pictureVersion
    val side = with(LocalDensity.current) { LocalConfiguration.current.let { maxOf(it.screenWidthDp, it.screenHeightDp).dp.roundToPx() } }
    // Every screen draws its own Backdrop: the decoded picture is kept, so a new screen shows it
    // on its first frame instead of a dark flash while it decodes again.
    val key = BackdropKey(wallpaper, version, side)
    val picture by produceState(BackdropCache.get(key), key) {
        if (wallpaper is Look.Wallpaper.Clouds) {
            value = null
        } else if (BackdropCache.get(key) == null) {
            value = withContext(Dispatchers.IO) { Look.loadBitmap(wallpaper, side)?.asImageBitmap() }
            BackdropCache.put(key, value)
        }
    }
    Box(modifier.fillMaxSize().background(Palette.Background)) {
        val shown = picture
        if (shown != null) {
            val blur = Look.choice.blur
            val dim = Look.choice.dim / 100f
            // The desktop blurs by blur × 0.45 px on a picture 960 px long; the same share of the
            // longer side here, as the radius Android's blur takes (σ ≈ 0.577 r + 0.5).
            val radius = with(LocalDensity.current) { (blur * 0.45f / 960f * side / 0.577f).toDp() }
            Image(
                shown, null,
                Modifier.matchParentSize().then(if (blur > 0) Modifier.blur(radius) else Modifier),
                contentScale = ContentScale.Crop,
            )
            // The veil keeps text readable on a bright picture; a little darker at the bottom.
            if (dim > 0f) {
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = dim * 0.84f), Color.Black.copy(alpha = (dim * 1.16f).coerceAtMost(1f))))))
            }
        } else if (wallpaper is Look.Wallpaper.Clouds) {
            val glow = Look.glow
            val clouds = Look.clouds(wallpaper.backdrop)
            Box(
                Modifier.matchParentSize().drawBehind {
                    drawRect(Brush.linearGradient(listOf(glow, Palette.Background), start = Offset.Zero, end = Offset(size.width * 0.55f, size.height * 0.55f)))
                    val longer = maxOf(size.width, size.height)
                    for (cloud in clouds) {
                        val radius = cloud.radius * longer
                        drawRect(
                            Brush.radialGradient(
                                0f to cloud.color.copy(alpha = cloud.strength),
                                0.45f to cloud.color.copy(alpha = cloud.strength * 0.45f),
                                1f to Color.Transparent,
                                center = Offset(size.width * cloud.x, size.height * cloud.y),
                                radius = radius,
                            ),
                        )
                    }
                },
            )
        }
        CompositionLocalProvider(LocalContentColor provides Palette.Text) { content() }
    }
}

private data class BackdropKey(val wallpaper: Look.Wallpaper, val version: Int, val side: Int)

/** The last decoded background picture; one at a time, as only one background is in use. */
private object BackdropCache {
    private var key: BackdropKey? = null
    private var bitmap: ImageBitmap? = null

    @Synchronized
    fun get(wanted: BackdropKey): ImageBitmap? = if (wanted == key) bitmap else null

    @Synchronized
    fun put(newKey: BackdropKey, newBitmap: ImageBitmap?) {
        if (newBitmap == null) return
        key = newKey
        bitmap = newBitmap
    }
}

val AccentBrush: Brush get() = Brush.linearGradient(listOf(Palette.Accent, Palette.AccentEnd))
