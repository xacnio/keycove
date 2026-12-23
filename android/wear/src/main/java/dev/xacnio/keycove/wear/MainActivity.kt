// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.ui.platform.LocalConfiguration
import androidx.wear.compose.foundation.lazy.AutoCenteringParams
import androidx.wear.compose.material.SwipeToDismissBox
import androidx.wear.compose.foundation.rememberSwipeToDismissBoxState

import android.content.pm.ApplicationInfo
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.wear.compose.foundation.lazy.ScalingLazyColumn
import androidx.wear.compose.foundation.lazy.items
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material.CircularProgressIndicator
import androidx.wear.compose.material.Colors
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.PositionIndicator
import androidx.wear.compose.material.Scaffold
import androidx.wear.compose.material.Text
import androidx.wear.compose.material.TimeText
import androidx.wear.compose.material.LocalTextStyle
import androidx.wear.compose.material.scrollAway
import com.google.android.gms.wearable.Wearable
import kotlinx.coroutines.delay

/** The phone's accent (indigo from older phones) and a lighter tint of it for text. */
private object Palette {
    private val Indigo = Color(0xFF7262FF)
    private val IndigoText = Color(0xFFB4ABFF)

    /** 0xRRGGBB ([CodeStore.accent]); observable so the colours redraw. */
    var accentRgb by mutableStateOf<Int?>(null)

    val Accent: Color get() = accentRgb?.let { Color(0xFF000000.toInt() or it) } ?: Indigo
    val AccentText: Color get() = accentRgb?.let { lerp(Accent, Color.White, 0.47f) } ?: IndigoText
    val Surface = Color(0xFF161621)
    val Text = Color(0xFFF0F0F5)
    val Dim = Color(0xFFACACC0)
    val Warn = Color(0xFFF2555A)
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Codes stay out of screenshots and recordings, except in debug builds.
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) {
            window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        }
        CodeStore.load(this)
        setContent { CodesApp() }
    }

    override fun onResume() {
        super.onResume()
        // The phone answers only while unlocked; stored codes show meanwhile.
        val messages = Wearable.getMessageClient(this)
        Wearable.getNodeClient(this).connectedNodes.addOnSuccessListener { nodes ->
            nodes.forEach { messages.sendMessage(it.id, REQUEST_PATH, ByteArray(0)) }
        }
    }
}

@Composable
private fun CodesApp() {
    val codes by CodeStore.codes.collectAsState()
    val icons by CodeStore.icons.collectAsState()
    val looks by CodeStore.looks.collectAsState()
    val accent by CodeStore.accent.collectAsState()
    SideEffect { Palette.accentRgb = accent }
    val listState = rememberScalingLazyListState()
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            value = System.currentTimeMillis()
            delay(1000 - value % 1000)
        }
    }
    // Full-screen code by id; swipe right to go back.
    var openId by rememberSaveable { mutableStateOf<String?>(null) }
    val open = codes.firstOrNull { it.id == openId }
    val swipe = rememberSwipeToDismissBoxState()
    MaterialTheme(colors = Colors(primary = Palette.Accent, secondary = Palette.AccentText, background = Color.Black, surface = Palette.Surface)) {
        SwipeToDismissBox(
            state = swipe,
            backgroundKey = "list",
            contentKey = open?.id ?: "list",
            hasBackground = open != null,
            onDismissed = { openId = null },
        ) { isBackground ->
            if (open != null && !isBackground) {
                BigCode(open, icons[open.id], looks[open.id], now) { openId = null }
            } else {
                Scaffold(
                    // The clock leaves with the heading, so cards never run under it.
                    timeText = { TimeText(if (codes.isEmpty()) Modifier else Modifier.scrollAway(listState, itemIndex = 1)) },
                    positionIndicator = { if (codes.isNotEmpty()) PositionIndicator(listState) },
                    modifier = Modifier.background(Color.Black),
                ) {
                    if (codes.isEmpty()) {
                        Empty()
                    } else {
                        // The heading keeps the first card clear of the clock and round edges.
                        ScalingLazyColumn(
                            Modifier.fillMaxSize(),
                            state = listState,
                            autoCentering = AutoCenteringParams(itemIndex = 0),
                        ) {
                            item(key = "heading") {
                                Text("Keycove", color = Palette.AccentText, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(bottom = 6.dp))
                            }
                            items(codes, key = { it.id }) { code -> CodeRow(code, icons[code.id], looks[code.id], now) { openId = code.id } }
                        }
                    }
                }
            }
        }
    }
}

/** Full-screen code; countdown ring on round screens, bar on square ones. */
@Composable
private fun BigCode(code: WatchCode, icon: ImageBitmap?, sentLook: String?, now: Long, onClose: () -> Unit) {
    val totp = remember(code) { Totp.of(code) }
    val round = LocalConfiguration.current.isScreenRound
    val left = totp?.secondsLeft(now) ?: 0
    val warn = left <= 5
    val ring = if (warn) Palette.Warn else Palette.Accent
    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .clickable(onClick = onClose),
        contentAlignment = Alignment.Center,
    ) {
        if (totp != null) {
            if (round) {
                CircularProgressIndicator(
                    progress = left.toFloat() / totp.period,
                    modifier = Modifier.fillMaxSize().padding(3.dp),
                    indicatorColor = ring,
                    trackColor = Palette.Accent.copy(alpha = 0.16f),
                    strokeWidth = 5.dp,
                )
            } else {
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                        .fillMaxWidth()
                        .height(5.dp)
                        .clip(RoundedCornerShape(3.dp))
                        .background(Palette.Accent.copy(alpha = 0.16f)),
                ) {
                    Box(
                        Modifier
                            .fillMaxHeight()
                            .fillMaxWidth(left.toFloat() / totp.period)
                            .background(ring),
                    )
                }
            }
        }
        Column(
            Modifier.padding(horizontal = if (round) 28.dp else 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            ItemIcon(code, icon, sentLook, 36.dp, Modifier.padding(bottom = 4.dp))
            Text(code.title, color = Palette.Text, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
            if (code.account.isNotBlank()) {
                Text(code.account, color = Palette.Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
            }
            CodeText(
                totp?.let { grouped(it.code(now)) } ?: "—",
                color = if (warn) Palette.Warn else Palette.Text,
                weight = FontWeight.SemiBold,
                largest = 36.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
            if (totp != null) Text("${left}s", color = if (warn) Palette.Warn else Palette.Dim, fontSize = 13.sp)
        }
    }
}

@Composable
private fun Empty() {
    Column(
        Modifier.fillMaxSize().padding(horizontal = 24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(stringResource(R.string.empty_title), color = Palette.Text, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Text(
            stringResource(R.string.empty_text),
            color = Palette.Dim,
            fontSize = 12.sp,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 6.dp),
        )
    }
}

@Composable
private fun CodeRow(code: WatchCode, icon: ImageBitmap?, sentLook: String?, now: Long, onOpen: () -> Unit) {
    val totp = remember(code) { Totp.of(code) }
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(22.dp))
            .background(Palette.Surface)
            .clickable(onClick = onOpen)
            .padding(horizontal = 14.dp, vertical = 8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            ItemIcon(code, icon, sentLook, 24.dp, Modifier.padding(end = 8.dp))
            Column(Modifier.weight(1f)) {
                Text(code.title, color = Palette.Text, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (code.account.isNotBlank()) {
                    Text(code.account, color = Palette.Dim, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        if (totp == null) {
            Text("—", color = Palette.Dim, fontSize = 20.sp)
            return@Column
        }
        val left = totp.secondsLeft(now)
        val color = if (left <= 5) Palette.Warn else Palette.AccentText
        Row(Modifier.fillMaxWidth().padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            CodeText(grouped(totp.code(now)), color, FontWeight.Medium, largest = 22.sp, modifier = Modifier.weight(1f))
            CircularProgressIndicator(
                progress = left.toFloat() / totp.period,
                modifier = Modifier.size(20.dp),
                indicatorColor = if (left <= 5) Palette.Warn else Palette.Accent,
                trackColor = Palette.Accent.copy(alpha = 0.18f),
                strokeWidth = 2.5.dp,
            )
        }
    }
}

/** A code on one line, shrunk to fit: small watches, large text and 8 digits must not cut it. */
@Composable
private fun CodeText(text: String, color: Color, weight: FontWeight, largest: TextUnit, modifier: Modifier = Modifier) {
    val style = LocalTextStyle.current.merge(TextStyle(fontFamily = FontFamily.Monospace, fontWeight = weight, fontSize = largest))
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(modifier) {
        // Every digit is as wide as the next, so only the length matters.
        val width = remember(text.length, style, measurer) { measurer.measure(text, style, softWrap = false, maxLines = 1).size.width }
        val fit = if (width > constraints.maxWidth) constraints.maxWidth * 0.98f / width else 1f
        Text(text, color = color, style = style, fontSize = largest * fit, maxLines = 1, softWrap = false)
    }
}

/** Site icon in a circle, else the letter on its colour. Older phones' values are derived here. */
@Composable
private fun ItemIcon(code: WatchCode, icon: ImageBitmap?, sentLook: String?, size: Dp, modifier: Modifier = Modifier) {
    if (icon != null) {
        // Opaque squares fill the circle; logos sit on dark, or light when dark and transparent.
        val look = remember(icon, code.look, sentLook) { IconLook.of(code.look) ?: IconLook.of(sentLook) ?: lookOf(icon) }
        if (look == IconLook.Full) {
            Image(icon, null, modifier.size(size).clip(CircleShape), contentScale = ContentScale.Crop)
        } else {
            Box(
                modifier.size(size).clip(CircleShape).background(if (look == IconLook.Light) Color(0xFFE4E4E7) else Color(0xFF2A2A3A)),
                contentAlignment = Alignment.Center,
            ) {
                Image(icon, null, Modifier.size(size * 0.66f), contentScale = ContentScale.Fit)
            }
        }
        return
    }
    val sent = code.color != 0
    val background = if (sent) {
        Color(0xFF000000.toInt() or code.color)
    } else {
        val hue = remember(code.title) { ((code.title.lowercase().hashCode() % 360) + 360) % 360f }
        Color.hsv(hue, 0.5f, 0.55f)
    }
    val letter = if (sent) code.initial.ifEmpty { "?" } else code.title.trim().firstOrNull()?.uppercase() ?: "?"
    Box(modifier.size(size).clip(CircleShape).background(background), contentAlignment = Alignment.Center) {
        Text(
            letter,
            color = Color.White,
            fontWeight = FontWeight.SemiBold,
            fontSize = (size.value * 0.5f).sp,
        )
    }
}

private enum class IconLook {
    Inset, Light, Full;

    companion object {
        /** Null for none or an unknown look. */
        fun of(name: String?): IconLook? = entries.firstOrNull { it.name.equals(name, ignoreCase = true) }
    }
}

/** Fallback for older phones; mirrors the phone's old rule. */
private fun lookOf(image: ImageBitmap): IconLook {
    val bitmap = image.asAndroidBitmap()
    val width = bitmap.width
    val height = bitmap.height
    val pixels = IntArray(width * height)
    bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
    var weight = 0f
    var luminance = 0f
    var clear = 0
    for (pixel in pixels) {
        val alpha = (pixel ushr 24) / 255f
        if (alpha < 0.5f) clear++
        val r = ((pixel shr 16) and 0xFF) / 255f
        val g = ((pixel shr 8) and 0xFF) / 255f
        val b = (pixel and 0xFF) / 255f
        luminance += alpha * (0.2126f * r + 0.7152f * g + 0.0722f * b)
        weight += alpha
    }
    fun solid(x: Int, y: Int) = (pixels[y * width + x] ushr 24) >= 0xF0
    val count = pixels.size
    if (width == height && clear * 50 < count && solid(0, 0) && solid(width - 1, 0) && solid(0, height - 1) && solid(width - 1, height - 1)) {
        return IconLook.Full
    }
    val seeThrough = clear * 10 > count
    return if (seeThrough && weight > 0f && luminance / weight < 0.32f) IconLook.Light else IconLook.Inset
}

private fun grouped(code: String): String = Totp.groupCode(code)
