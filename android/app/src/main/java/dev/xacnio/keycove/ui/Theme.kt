// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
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
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.roundToInt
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
import uniffi.keycove_mobile.LookVeil
import uniffi.keycove_mobile.lookVeil

object Palette {
    /** Reading it in a composable recomposes on change. */
    val light: Boolean get() = Look.light
    val Background get() = if (light) Color(0xFFF1F1F6) else Color(0xFF0D0D14)
    val Surface get() = if (light) Color(0xFFFBFBFD) else Color(0xFF161621)
    val Field get() = if (light) Color(0xFFF4F4F8) else Color(0xFF1B1B27)
    val Raised get() = if (light) Color(0xFFFFFFFF) else Color(0xFF20202D)
    val Line get() = if (light) Color(0xFFDADAE4) else Color(0xFF282838)
    val Text get() = if (light) Color(0xFF16161F) else Color(0xFFF0F0F5)
    val Dim get() = if (light) Color(0xFF3C3C4F) else Color(0xFFACACC0)
    val Mute get() = if (light) Color(0xFF5C5C70) else Color(0xFF77778E)

    /** Light on dark, dark on light (edges, faint marks). */
    fun ink(alpha: Float): Color = if (light) Color.Black.copy(alpha = alpha * 0.7f) else Color.White.copy(alpha = alpha)
    /** Reading it in a composable recomposes on change. */
    val Accent: Color get() = Look.accent
    val AccentEnd: Color get() = Look.accentEnd
    val AccentText: Color get() = Look.accentText
    val Success get() = if (light) Color(0xFF12915A) else Color(0xFF3DD68C)
    val Warn get() = if (light) Color(0xFFB06A00) else Color(0xFFF5B83D)
    val Danger get() = if (light) Color(0xFFD5353B) else Color(0xFFF2555A)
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

private fun colors() = (if (Palette.light) lightColorScheme() else darkColorScheme()).copy(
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
    val systemDark = isSystemInDarkTheme()
    if (Look.systemLight == systemDark) Look.systemLight = !systemDark
    val light = Palette.light
    // System bar icons: dark on the light theme.
    val view = LocalView.current
    if (!view.isInEditMode) {
        SideEffect {
            val window = (view.context as? android.app.Activity)?.window ?: return@SideEffect
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = light
                isAppearanceLightNavigationBars = light
            }
        }
    }
    MaterialTheme(colorScheme = colors(), typography = typography, content = content)
}

@Composable
fun Backdrop(modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    val wallpaper = Look.wallpaper
    val version = Look.pictureVersion
    val configuration = LocalConfiguration.current
    val density = LocalDensity.current
    val side = with(density) { maxOf(configuration.screenWidthDp, configuration.screenHeightDp).dp.roundToPx() }
    // The decoded picture is cached so a new screen's first frame shows it instead of a dark flash.
    val key = BackdropKey(wallpaper, version, side, Palette.light)
    // The old picture stays up while a new one loads, but the glass blur must not be made from it.
    val loaded by produceState(BackdropCache.get(key)?.let { key to it }, key) {
        if (wallpaper is Look.Wallpaper.Clouds) {
            value = null
        } else {
            val cached = BackdropCache.get(key)
            if (cached != null) {
                value = key to cached
            } else {
                val bitmap = withContext(Dispatchers.IO) { Look.loadBitmap(wallpaper, side)?.asImageBitmap() }
                BackdropCache.put(key, bitmap)
                value = bitmap?.let { key to it }
            }
        }
    }
    val picture = loaded?.second
    val current = loaded?.takeIf { it.first == key }?.second
    // Blurred once at low resolution, not live behind each pane.
    val clouds = (wallpaper as? Look.Wallpaper.Clouds)?.let { Look.clouds(it.backdrop) }
    val glow = Look.glow
    val dim = Look.choice.dim
    val frostKey = FrostKey(
        key, glow, dim, clouds,
        with(density) { configuration.screenWidthDp.dp.roundToPx() } / FROST_SCALE,
        with(density) { configuration.screenHeightDp.dp.roundToPx() } / FROST_SCALE,
        with(density) { 22.dp.toPx() } / FROST_SCALE,
    )
    val frostImage = produceState(FrostCache.get(frostKey), frostKey, current) {
        val shown = current
        if (FrostCache.get(frostKey) != null || (clouds == null && shown == null)) {
            value = FrostCache.get(frostKey)
            return@produceState
        }
        value = withContext(Dispatchers.Default) { renderFrost(frostKey, shown, Palette.Background) }
        FrostCache.put(frostKey, value)
    }
    val frost = remember { Frost(frostImage) }
    Box(
        modifier
            .fillMaxSize()
            .background(Palette.Background)
            .onGloballyPositioned {
                frost.coordinates = it
                frost.size = it.size
            },
    ) {
        Box(Modifier.matchParentSize()) { BackdropLayers(picture, wallpaper, side) }
        CompositionLocalProvider(LocalContentColor provides Palette.Text, LocalFrost provides frost) { content() }
    }
}

/** One small blurred copy of the static backdrop serves every pane and frame; no live blur. */
class Frost internal constructor(private val picture: State<ImageBitmap?>) {
    val image: ImageBitmap? get() = picture.value
    /** Panes are placed by it; the image covers its size. */
    var coordinates: androidx.compose.ui.layout.LayoutCoordinates? = null
    var size by mutableStateOf(IntSize.Zero)
}

/** Null outside a [Backdrop]. */
val LocalFrost = staticCompositionLocalOf<Frost?> { null }

/** Downscale factor of the blurred copy. */
private const val FROST_SCALE = 8

private data class FrostKey(
    val backdrop: BackdropKey,
    val glow: Color,
    val dim: Int,
    val clouds: List<Look.Cloud>?,
    val width: Int,
    val height: Int,
    val radius: Float,
)

private object FrostCache {
    private var key: FrostKey? = null
    private var image: ImageBitmap? = null

    @Synchronized
    fun get(wanted: FrostKey): ImageBitmap? = if (wanted == key) image else null

    @Synchronized
    fun put(newKey: FrostKey, newImage: ImageBitmap?) {
        if (newImage == null) return
        key = newKey
        image = newImage
    }
}

/** As [BackdropLayers] draws it, minus the picture's own blur. */
private fun renderFrost(key: FrostKey, picture: ImageBitmap?, background: Color): ImageBitmap {
    val width = key.width.coerceAtLeast(1)
    val height = key.height.coerceAtLeast(1)
    val image = ImageBitmap(width, height)
    CanvasDrawScope().draw(Density(1f), LayoutDirection.Ltr, androidx.compose.ui.graphics.Canvas(image), Size(width.toFloat(), height.toFloat())) {
        drawRect(background)
        if (picture != null) {
            // Crop to fill, as ContentScale.Crop.
            val scale = maxOf(width / picture.width.toFloat(), height / picture.height.toFloat())
            val sourceWidth = (width / scale).toInt().coerceIn(1, picture.width)
            val sourceHeight = (height / scale).toInt().coerceIn(1, picture.height)
            drawImage(
                picture,
                srcOffset = IntOffset((picture.width - sourceWidth) / 2, (picture.height - sourceHeight) / 2),
                srcSize = IntSize(sourceWidth, sourceHeight),
                dstSize = IntSize(width, height),
                filterQuality = FilterQuality.Medium,
            )
            lookVeil(key.dim.coerceIn(0, 100).toUByte(), key.backdrop.light, key.backdrop.wallpaper is Look.Wallpaper.Custom)?.let { drawVeil(it) }
        } else if (key.clouds != null) {
            drawClouds(key.glow, key.clouds)
        }
    }
    boxBlur(image.asAndroidBitmap(), (key.radius / 2f).roundToInt().coerceAtLeast(1))
    image.prepareToDraw()
    return image
}

/** For the next screen's first frame. */
private object BlurCache {
    private var key: Any? = null
    private var image: ImageBitmap? = null

    @Synchronized
    fun get(wanted: Any): ImageBitmap? = if (wanted == key) image else null

    @Synchronized
    fun put(newKey: Any, newImage: ImageBitmap?) {
        if (newImage == null) return
        key = newKey
        image = newImage
    }
}

/** [radius] as Android's blur takes it. Done at quarter size, where it is quick. */
private fun blurPicture(picture: ImageBitmap, radius: Float): ImageBitmap {
    val scale = 4
    val source = picture.asAndroidBitmap()
    val small = android.graphics.Bitmap.createScaledBitmap(
        source.copy(android.graphics.Bitmap.Config.ARGB_8888, false),
        (source.width / scale).coerceAtLeast(1),
        (source.height / scale).coerceAtLeast(1),
        true,
    ).let { if (it.isMutable) it else it.copy(android.graphics.Bitmap.Config.ARGB_8888, true) }
    // Android's radius r is σ ≈ 0.577 r + 0.5; three box blurs of radius ρ come close to σ = ρ.
    val sigma = (0.577f * radius + 0.5f) / scale
    boxBlur(small, sigma.roundToInt().coerceAtLeast(1))
    return small.asImageBitmap().also { it.prepareToDraw() }
}

/** Approximates a gaussian; in place. */
private fun boxBlur(bitmap: android.graphics.Bitmap, radius: Int) {
    val width = bitmap.width
    val height = bitmap.height
    val pixels = IntArray(width * height)
    bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
    val scratch = IntArray(pixels.size)
    repeat(3) {
        blurPass(pixels, scratch, width, height, radius, horizontal = true)
        blurPass(scratch, pixels, width, height, radius, horizontal = false)
    }
    bitmap.setPixels(pixels, 0, width, 0, 0, width, height)
}

private fun blurPass(from: IntArray, to: IntArray, width: Int, height: Int, radius: Int, horizontal: Boolean) {
    val lines = if (horizontal) height else width
    val length = if (horizontal) width else height
    val span = radius * 2 + 1
    for (line in 0 until lines) {
        fun at(index: Int): Int {
            val clamped = index.coerceIn(0, length - 1)
            return if (horizontal) line * width + clamped else clamped * width + line
        }
        var a = 0
        var r = 0
        var g = 0
        var b = 0
        for (index in -radius..radius) {
            val pixel = from[at(index)]
            a += pixel ushr 24
            r += pixel shr 16 and 0xFF
            g += pixel shr 8 and 0xFF
            b += pixel and 0xFF
        }
        for (index in 0 until length) {
            to[at(index)] = ((a / span) shl 24) or ((r / span) shl 16) or ((g / span) shl 8) or (b / span)
            val leaving = from[at(index - radius)]
            val coming = from[at(index + radius + 1)]
            a += (coming ushr 24) - (leaving ushr 24)
            r += (coming shr 16 and 0xFF) - (leaving shr 16 and 0xFF)
            g += (coming shr 8 and 0xFF) - (leaving shr 8 and 0xFF)
            b += (coming and 0xFF) - (leaving and 0xFF)
        }
    }
}

/** The library's [lookVeil]: slightly darker at the bottom; white on the light theme. */
private fun DrawScope.drawVeil(veil: LookVeil) {
    val shade = if (veil.shade >= 0.5) Color.White else Color.Black
    drawRect(Brush.verticalGradient(listOf(shade.copy(alpha = veil.top.toFloat()), shade.copy(alpha = veil.bottom.toFloat()))))
}

private fun DrawScope.drawClouds(glow: Color, clouds: List<Look.Cloud>) {
    drawRect(Brush.linearGradient(listOf(glow, Palette.Background), start = Offset.Zero, end = Offset(size.width * 0.55f, size.height * 0.55f)))
    val longer = maxOf(size.width, size.height)
    for (cloud in clouds) {
        drawRect(
            Brush.radialGradient(
                0f to cloud.color.copy(alpha = cloud.strength),
                0.45f to cloud.color.copy(alpha = cloud.strength * 0.45f),
                1f to Color.Transparent,
                center = Offset(size.width * cloud.x, size.height * cloud.y),
                radius = cloud.radius * longer,
            ),
        )
    }
}

@Composable
private fun BoxScope.BackdropLayers(picture: ImageBitmap?, wallpaper: Look.Wallpaper, side: Int) {
    val shown = picture
    if (shown != null) {
        val blur = Look.choice.blur
        val dim = Look.choice.dim
        // Desktop blurs by blur × 0.45 px on a 960 px picture; same share of the longer side here.
        val radius = blur * 0.45f / 960f * side / 0.577f
        // Blurred once into a small bitmap: a live full-screen blur is redone every frame of a slide.
        val blurKey = Triple(shown, blur, side)
        val blurred by produceState(BlurCache.get(blurKey), blurKey) {
            if (blur <= 0 || value != null) return@produceState
            value = withContext(Dispatchers.Default) { blurPicture(shown, radius) }
            BlurCache.put(blurKey, value)
        }
        Image(
            if (blur > 0) blurred ?: shown else shown, null,
            Modifier.matchParentSize(),
            contentScale = ContentScale.Crop,
        )
        val light = Palette.light
        val own = wallpaper is Look.Wallpaper.Custom
        val veil = remember(dim, light, own) { lookVeil(dim.coerceIn(0, 100).toUByte(), light, own) }
        if (veil != null) Box(Modifier.matchParentSize().drawBehind { drawVeil(veil) })
    } else if (wallpaper is Look.Wallpaper.Clouds) {
        val glow = Look.glow
        val clouds = Look.clouds(wallpaper.backdrop)
        Box(Modifier.matchParentSize().drawBehind { drawClouds(glow, clouds) })
    }
}

private data class BackdropKey(val wallpaper: Look.Wallpaper, val version: Int, val side: Int, val light: Boolean)

/** One at a time: only one background is in use. */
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
