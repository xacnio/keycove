package dev.xacnio.keycove.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Accessibility
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Renewals
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.settings.openNotificationSettings
import dev.xacnio.keycove.ui.settings.rememberNotificationAsk
import kotlinx.coroutines.delay

/**
 * The "get ready" screen after setup: once per install, in the app-wide prefs (not per profile).
 * A phone that had a vault before this screen existed never has the key, so it never shows there.
 */
object Onboarding {
    /** false: due (setup just finished); true: shown and closed; absent: never due (an older install). */
    private const val KEY = "onboarded"

    /**
     * Setup made or joined a vault on this phone. The first time, with a single profile, the screen
     * is due; a new profile's setup on a phone that never saw it (from before it existed) marks it seen.
     */
    fun setupFinished() {
        val prefs = Session.prefs()
        if (prefs.contains(KEY)) return
        prefs.edit().putBoolean(KEY, Profiles.several).apply()
    }

    /** Due until closed: a lock while away in Android's settings brings it back after unlocking. */
    val pending: Boolean get() = !Session.prefs().getBoolean(KEY, true)

    fun finish() {
        Session.prefs().edit().putBoolean(KEY, true).apply()
    }
}

/** The wizard's pages, in order; the ones between Welcome and Ready are the system parts to switch on. */
private enum class Step { Welcome, Autofill, Floating, Notify, Passkeys, Ready }

private val Step.feature: Boolean get() = this != Step.Welcome && this != Step.Ready

private val Step.icon: ImageVector
    get() = when (this) {
        Step.Autofill -> Icons.Outlined.Keyboard
        Step.Floating -> Icons.Outlined.Accessibility
        Step.Notify -> Icons.Outlined.NotificationsActive
        Step.Passkeys -> Icons.Outlined.Fingerprint
        else -> Icons.Outlined.CheckCircle
    }

@Composable
private fun Step.title(): String = when (this) {
    Step.Autofill -> stringResource(R.string.onboard_autofill_title)
    Step.Floating -> stringResource(R.string.floating_button)
    Step.Notify -> stringResource(R.string.onboard_notify_title)
    Step.Passkeys -> stringResource(R.string.passkey_section)
    Step.Welcome -> stringResource(R.string.onboard_welcome_title)
    Step.Ready -> stringResource(R.string.onboard_ready_title)
}

@Composable
private fun Step.points(): List<String> = when (this) {
    Step.Autofill -> listOf(
        stringResource(R.string.onboard_autofill_point_1),
        stringResource(R.string.onboard_autofill_point_2),
        stringResource(R.string.onboard_autofill_point_3),
    )
    Step.Floating -> listOf(
        stringResource(R.string.onboard_floating_point_1),
        stringResource(R.string.onboard_floating_point_2),
        stringResource(R.string.onboard_floating_point_3),
    )
    Step.Notify -> listOf(
        stringResource(R.string.onboard_notify_point_1),
        stringResource(R.string.onboard_notify_point_2),
    )
    Step.Passkeys -> listOf(
        stringResource(R.string.onboard_passkeys_point_1),
        stringResource(R.string.onboard_passkeys_point_2),
    )
    else -> emptyList()
}

/**
 * The system parts that make Keycove fill everywhere, one page each: what it does (drawn, with
 * made-up data), a way to switch it on and where it stands (read again on coming back from
 * Android's settings). Nothing here is required: Skip moves on, Not now and Done just close.
 */
@Composable
fun OnboardScreen(onClose: () -> Unit) {
    val context = LocalContext.current
    val close = {
        Onboarding.finish()
        onClose()
    }
    // Decided once: no page comes or goes while the wizard is open.
    val steps = remember {
        buildList {
            add(Step.Welcome)
            add(Step.Autofill)
            add(Step.Floating)
            if (android.os.Build.VERSION.SDK_INT >= 33) add(Step.Notify)
            if (Features.passkeysSupported) add(Step.Passkeys)
            add(Step.Ready)
        }
    }
    val features = remember(steps) { steps.filter { it.feature } }
    var at by rememberSaveable { mutableIntStateOf(0) }
    val go = { to: Int -> at = to.coerceIn(0, steps.lastIndex) }
    BackHandler { if (at == 0) close() else go(at - 1) }

    var refresh by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        refresh++
        onPauseOrDispose { }
    }
    val on: Map<Step, Boolean> = remember(refresh) {
        mapOf(
            Step.Autofill to Features.autofillOn(context),
            Step.Floating to (Features.accessibilityOn(context) && Features.bubble),
            Step.Notify to (Renewals.enabled && Renewals.allowed(context)),
            Step.Passkeys to Features.passkeysOn(context),
        )
    }
    // Android asks only twice; once answered here, the next tap goes to its notification settings.
    var notifyAsked by remember { mutableStateOf(false) }
    val askNotify = rememberNotificationAsk {
        notifyAsked = true
        refresh++
    }
    val setUpAccessibility = rememberAccessibilitySetup()
    val turnOn = { step: Step ->
        when (step) {
            Step.Autofill -> Features.openAutofillSettings(context)
            // On but hidden in Keycove's own settings: show it again; else the disclosure, then
            // Android's accessibility settings.
            Step.Floating -> if (Features.accessibilityOn(context)) {
                Features.bubble = true
                refresh++
            } else {
                setUpAccessibility()
            }
            Step.Notify -> {
                Renewals.enabled = true
                if (Renewals.needsAsking(context) && !notifyAsked) askNotify() else openNotificationSettings(context)
                refresh++
            }
            Step.Passkeys -> Features.openPasskeySettings(context)
            else -> Unit
        }
    }

    // Switched on during this visit to its page (back from Android's settings, or the permission
    // answered): it shows On for a moment, then the next page comes.
    val step = steps[at]
    val offOnArrival = remember(at) { step.feature && on[step] != true }
    val nowOn = on[step] == true
    LaunchedEffect(at, nowOn) {
        if (offOnArrival && nowOn) {
            delay(800)
            go(at + 1)
        }
    }

    Backdrop {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            TopBar(
                step = step,
                number = if (step == Step.Ready) features.size else features.indexOf(step) + 1,
                count = features.size,
                onBack = { go(at - 1) },
                onNotNow = close,
            )
            AnimatedContent(
                targetState = at,
                transitionSpec = {
                    val way = if (targetState > initialState) 1 else -1
                    (slideInHorizontally(tween(320)) { it * way } + fadeIn(tween(220))) togetherWith
                        (slideOutHorizontally(tween(320)) { -it * way } + fadeOut(tween(180)))
                },
                modifier = Modifier.weight(1f).fillMaxWidth(),
                label = "onboard-page",
            ) { index ->
                when (val page = steps[index]) {
                    Step.Welcome -> WelcomePage(features, onStart = { go(1) }, onNotNow = close)
                    Step.Ready -> ReadyPage(features, on, onOpen = { go(steps.indexOf(it)) }, onDone = close)
                    else -> FeaturePage(
                        page,
                        on = on[page] == true,
                        onTurnOn = { turnOn(page) },
                        onNext = { go(index + 1) },
                    )
                }
            }
        }
    }
}

/** Back, the steps so far and "Not now"; empty on the welcome page, which has its own way out. */
@Composable
private fun TopBar(step: Step, number: Int, count: Int, onBack: () -> Unit, onNotNow: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(56.dp)) {
        AnimatedVisibility(step != Step.Welcome, enter = fadeIn(), exit = fadeOut()) {
            Row(Modifier.fillMaxSize().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                Column(Modifier.weight(1f).padding(horizontal = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        repeat(count) { i ->
                            val done by animateColorAsState(
                                if (i < number) Palette.Accent else Palette.ink(0.14f),
                                label = "onboard-progress",
                            )
                            Box(Modifier.weight(1f).height(4.dp).clip(CircleShape).background(done))
                        }
                    }
                    if (step.feature) {
                        Text(
                            stringResource(R.string.onboard_step, number, count),
                            color = Palette.Dim,
                            style = MaterialTheme.typography.labelSmall.copy(shadow = TextLift),
                        )
                    }
                }
                if (step.feature) {
                    QuietButton(stringResource(R.string.onboard_not_now), onNotNow, color = Palette.Dim)
                } else {
                    Spacer(Modifier.width(16.dp))
                }
            }
        }
    }
}

/**
 * A column that scrolls only when it does not fit (very small screens), centred when it does,
 * with the buttons under it.
 */
@Composable
private fun PageFrame(
    centered: Boolean,
    buttons: @Composable ColumnScope.() -> Unit,
    content: @Composable ColumnScope.(height: Dp) -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val height = maxHeight
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .heightIn(min = height)
                    .padding(horizontal = 24.dp, vertical = 8.dp),
                verticalArrangement = if (centered) Arrangement.Center else Arrangement.Top,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) { content(height) }
        }
        Column(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 8.dp), content = buttons)
    }
}

@Composable
private fun WelcomePage(features: List<Step>, onStart: () -> Unit, onNotNow: () -> Unit) {
    PageFrame(
        centered = true,
        buttons = {
            PrimaryButton(stringResource(R.string.onboard_start), onStart, Modifier.fillMaxWidth())
            QuietButton(stringResource(R.string.onboard_not_now), onNotNow, Modifier.fillMaxWidth().height(48.dp), color = Palette.Dim)
        },
    ) {
        Logo(80)
        Spacer(Modifier.height(20.dp))
        Text(
            stringResource(R.string.onboard_welcome_title),
            style = MaterialTheme.typography.headlineSmall.copy(shadow = TextLift),
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            stringResource(R.string.onboard_welcome_text),
            color = Palette.Dim,
            style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift),
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(horizontal = 4.dp),
        )
        Spacer(Modifier.height(28.dp))
        // The steps ahead, at a glance.
        Panel {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 16.dp), verticalAlignment = Alignment.Top) {
                features.forEach { feature ->
                    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                        FeatureIcon(feature, 44.dp)
                        Spacer(Modifier.height(8.dp))
                        Text(
                            feature.title(),
                            color = Palette.Text,
                            style = MaterialTheme.typography.labelMedium,
                            textAlign = TextAlign.Center,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(horizontal = 2.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun FeaturePage(step: Step, on: Boolean, onTurnOn: () -> Unit, onNext: () -> Unit) {
    PageFrame(
        centered = false,
        buttons = {
            PrimaryButton(
                stringResource(if (on) R.string.onboard_next else R.string.onboard_turn_on),
                if (on) onNext else onTurnOn,
                Modifier.fillMaxWidth(),
            )
            // Kept in place while on, so nothing above it jumps.
            Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
                if (!on) QuietButton(stringResource(R.string.onboard_skip), onNext, Modifier.fillMaxWidth(), color = Palette.Dim)
            }
        },
    ) { height ->
        Box(Modifier.fillMaxWidth().height((height * 0.44f).coerceIn(170.dp, 340.dp)), contentAlignment = Alignment.Center) {
            Illustration(step)
            // Qualified: the page's column would otherwise claim it.
            androidx.compose.animation.AnimatedVisibility(
                on,
                Modifier.align(Alignment.TopEnd),
                enter = scaleIn(spring(Spring.DampingRatioMediumBouncy)) + fadeIn(),
                exit = scaleOut() + fadeOut(),
            ) { OnBadge() }
        }
        Spacer(Modifier.height(20.dp))
        Text(
            step.title(),
            style = MaterialTheme.typography.headlineSmall.copy(shadow = TextLift),
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(14.dp))
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            step.points().forEach { Point(it) }
        }
    }
}

@Composable
private fun ReadyPage(features: List<Step>, on: Map<Step, Boolean>, onOpen: (Step) -> Unit, onDone: () -> Unit) {
    PageFrame(
        centered = true,
        buttons = {
            PrimaryButton(stringResource(R.string.onboard_done), onDone, Modifier.fillMaxWidth())
            Spacer(Modifier.height(48.dp))
        },
    ) {
        Box(
            Modifier.size(76.dp).clip(CircleShape).background(Palette.Success.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(40.dp))
        }
        Spacer(Modifier.height(20.dp))
        Text(
            stringResource(R.string.onboard_ready_title),
            style = MaterialTheme.typography.headlineSmall.copy(shadow = TextLift),
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(10.dp))
        Text(
            stringResource(R.string.onboard_ready_text),
            color = Palette.Dim,
            style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift),
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(24.dp))
        Panel {
            features.forEachIndexed { i, feature ->
                val isOn = on[feature] == true
                Row(
                    Modifier
                        .fillMaxWidth()
                        .then(if (isOn) Modifier else Modifier.clickable { onOpen(feature) })
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    FeatureIcon(feature, 36.dp, dim = !isOn)
                    Text(
                        feature.title(),
                        color = if (isOn) Palette.Text else Palette.Dim,
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.weight(1f),
                    )
                    if (isOn) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            Icon(Icons.Outlined.CheckCircle, null, tint = Palette.Success, modifier = Modifier.size(18.dp))
                            Text(stringResource(R.string.onboard_on), color = Palette.Success, style = MaterialTheme.typography.labelLarge)
                        }
                    } else {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(stringResource(R.string.onboard_off), color = Palette.Mute, style = MaterialTheme.typography.labelLarge)
                            Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, null, tint = Palette.Mute, modifier = Modifier.size(20.dp))
                        }
                    }
                }
                if (i < features.lastIndex) {
                    Box(Modifier.fillMaxWidth().padding(start = 66.dp).height(1.dp).background(Palette.ink(0.07f)))
                }
            }
        }
    }
}

@Composable
private fun FeatureIcon(step: Step, size: Dp, dim: Boolean = false) {
    Box(
        Modifier.size(size).clip(CircleShape).background(if (dim) Palette.ink(0.08f) else Palette.Accent.copy(alpha = 0.16f)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(step.icon, null, tint = if (dim) Palette.Mute else Palette.AccentText, modifier = Modifier.size(size * 0.52f))
    }
}

/** One thing the feature does, after a tick. */
@Composable
private fun Point(text: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(
            Modifier.padding(top = 1.dp).size(20.dp).clip(CircleShape).background(Palette.Accent.copy(alpha = 0.18f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Check, null, tint = Palette.AccentText, modifier = Modifier.size(13.dp))
        }
        Text(text, color = Palette.Text, style = MaterialTheme.typography.bodyMedium.copy(shadow = TextLift), modifier = Modifier.weight(1f))
    }
}

/** The green "On ✓" over the drawing, once the feature is on. */
@Composable
private fun OnBadge() {
    Row(
        Modifier
            .padding(4.dp)
            .clip(RoundedCornerShape(50))
            .background(Palette.Success.copy(alpha = 0.18f))
            .border(1.dp, Palette.Success.copy(alpha = 0.45f), RoundedCornerShape(50))
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(stringResource(R.string.onboard_on), color = Palette.Success, style = MaterialTheme.typography.labelLarge)
        Icon(Icons.Outlined.Check, null, tint = Palette.Success, modifier = Modifier.size(16.dp))
    }
}

// ---------------------------------------------------------------------------------------------
// The drawings: each laid out on a fixed 300 x 240 stage, then scaled to the room it gets, so
// they look the same on every phone and at every font size. Made-up data only.
// ---------------------------------------------------------------------------------------------

private val StageWidth = 300.dp
private val StageHeight = 240.dp
private const val DemoEmail = "ada@example.com"
private const val DemoSite = "example.com"

@Composable
private fun Illustration(step: Step) {
    BoxWithConstraints(Modifier.fillMaxSize().clearAndSetSemantics { }, contentAlignment = Alignment.Center) {
        val scale = minOf(maxWidth / StageWidth, maxHeight / StageHeight)
        // A soft glow of the accent behind the drawing.
        Box(
            Modifier
                .size(minOf(maxWidth, maxHeight) * 1.1f)
                .background(Brush.radialGradient(listOf(Palette.Accent.copy(alpha = 0.22f), Color.Transparent))),
        )
        val density = LocalDensity.current
        CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale = 1f)) {
            Box(Modifier.requiredSize(StageWidth, StageHeight).graphicsLayer { scaleX = scale; scaleY = scale }) {
                when (step) {
                    Step.Autofill -> AutofillDemo()
                    Step.Floating -> FloatingDemo()
                    Step.Notify -> NotifyDemo()
                    Step.Passkeys -> PasskeyDemo()
                    else -> Unit
                }
            }
        }
    }
}

/** A looping 0..1 clock for a drawing's little story. */
@Composable
private fun loop(millis: Int): Float {
    val transition = rememberInfiniteTransition(label = "onboard-demo")
    val t by transition.animateFloat(0f, 1f, infiniteRepeatable(tween(millis, easing = LinearEasing)), label = "onboard-demo-t")
    return t
}

/** 0 before [from], 1 after [to], a straight line between. */
private fun ramp(t: Float, from: Float, to: Float) = ((t - from) / (to - from)).coerceIn(0f, 1f)

/** Small text in a drawing: sizes in dp, as the stage has no font scale. */
@Composable
private fun Mini(
    text: String,
    size: Float,
    modifier: Modifier = Modifier,
    color: Color = Palette.Text,
    weight: FontWeight = FontWeight.Normal,
    maxLines: Int = 1,
) {
    Text(
        text,
        modifier,
        color = color,
        style = MaterialTheme.typography.bodySmall.copy(fontSize = size.sp, lineHeight = (size * 1.3f).sp, fontWeight = weight),
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
}

/** A small phone: its frame and screen, with the content laid out from the top. */
@Composable
private fun Phone(width: Dp, modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    val shape = RoundedCornerShape(24.dp)
    Box(
        modifier
            .size(width, StageHeight)
            .shadow(16.dp, shape)
            .clip(shape)
            .background(Palette.Surface)
            .border(1.5.dp, Palette.ink(0.14f), shape),
    ) {
        Box(Modifier.align(Alignment.TopCenter).padding(top = 7.dp).size(34.dp, 5.dp).clip(CircleShape).background(Palette.ink(0.16f)))
        content()
    }
}

/** A sign-in field in a drawing: its icon and what is typed in it (dots for a password). */
@Composable
private fun MiniField(icon: ImageVector, text: String, focused: Boolean, filled: Float, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(7.dp)
    Row(
        modifier
            .fillMaxWidth()
            .height(24.dp)
            .clip(shape)
            .background(Palette.Raised)
            .border(1.dp, if (focused) Palette.Accent else Palette.ink(0.10f), shape)
            .padding(horizontal = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Icon(icon, null, tint = Palette.Mute, modifier = Modifier.size(11.dp))
        Box(Modifier.weight(1f)) {
            // Empty: a faint placeholder bar.
            Box(Modifier.align(Alignment.CenterStart).size(48.dp, 4.dp).alpha(1f - filled).clip(CircleShape).background(Palette.ink(0.10f)))
            Mini(text, 8.5f, Modifier.alpha(filled), weight = FontWeight.Medium)
        }
    }
}

/** A tiny "Sign in" button: the accent bar. */
@Composable
private fun MiniButton(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().height(20.dp).clip(RoundedCornerShape(7.dp)).background(AccentBrush))
}

/** A few faint bars, as the rest of an app's screen. */
@Composable
private fun ColumnScope.FillerLines(widths: List<Float>) {
    widths.forEach {
        Box(Modifier.fillMaxWidth(it).height(5.dp).clip(CircleShape).background(Palette.ink(0.08f)))
        Spacer(Modifier.height(6.dp))
    }
}

/** Autofill: the login form, and above the keyboard Keycove's suggestion; a tap on it fills the form. */
@Composable
private fun BoxScope.AutofillDemo() {
    val t = loop(3600)
    val press = ramp(t, 0.28f, 0.34f) * (1f - ramp(t, 0.40f, 0.46f))
    val filled = ramp(t, 0.42f, 0.48f) * (1f - ramp(t, 0.92f, 0.98f))
    Phone(168.dp, Modifier.align(Alignment.Center)) {
        Column(Modifier.fillMaxSize().padding(start = 10.dp, end = 10.dp, top = 22.dp, bottom = 8.dp)) {
            Mini(DemoSite, 11f, weight = FontWeight.SemiBold)
            Spacer(Modifier.height(10.dp))
            MiniField(Icons.Outlined.Person, DemoEmail, focused = filled < 0.5f, filled = filled)
            Spacer(Modifier.height(6.dp))
            MiniField(Icons.Outlined.Lock, "••••••••••", focused = false, filled = filled)
            Spacer(Modifier.height(8.dp))
            MiniButton()
            Spacer(Modifier.weight(1f))
            // The suggestion strip above the keyboard.
            val strip = RoundedCornerShape(8.dp)
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(26.dp)
                    .scale(1f - 0.04f * press)
                    .clip(strip)
                    .background(Palette.Raised)
                    .background(Palette.Accent.copy(alpha = 0.10f + 0.22f * press))
                    .border(1.dp, Palette.Accent.copy(alpha = 0.45f + 0.5f * press), strip)
                    .padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Logo(14)
                Mini(DemoEmail, 8.5f, Modifier.weight(1f), weight = FontWeight.Medium)
            }
            Spacer(Modifier.height(5.dp))
            MiniKeyboard()
        }
    }
}

/** A keyboard's outline: three rows of keys and a space bar. */
@Composable
private fun MiniKeyboard() {
    val key = Palette.ink(0.13f)
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(6.dp)).background(Palette.ink(0.04f)).padding(4.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        listOf(10, 9, 7).forEach { keys ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterHorizontally)) {
                repeat(keys) { Box(Modifier.size(10.dp, 12.dp).clip(RoundedCornerShape(2.5.dp)).background(key)) }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Box(Modifier.size(23.dp, 12.dp).clip(RoundedCornerShape(2.5.dp)).background(key))
            Box(Modifier.weight(1f).height(12.dp).clip(RoundedCornerShape(2.5.dp)).background(key))
            Box(Modifier.size(23.dp, 12.dp).clip(RoundedCornerShape(2.5.dp)).background(key))
        }
    }
}

/** The floating button: the round bubble by a sign-in field, pulsing; tapped, it lists accounts, and one fills the field. */
@Composable
private fun BoxScope.FloatingDemo() {
    val t = loop(4200)
    val list = ramp(t, 0.40f, 0.46f) * (1f - ramp(t, 0.70f, 0.75f))
    val filled = ramp(t, 0.72f, 0.77f) * (1f - ramp(t, 0.94f, 0.99f))
    val pick = ramp(t, 0.60f, 0.64f)
    val press = ramp(t, 0.34f, 0.38f) * (1f - ramp(t, 0.40f, 0.44f))
    // Two soft rings going out while the bubble waits.
    val ring = (t * 5f) % 1f * (1f - ramp(t, 0.36f, 0.40f))

    val phoneX = 46.dp
    val phoneWidth = 168.dp
    Phone(phoneWidth, Modifier.offset(x = phoneX)) {
        Column(Modifier.fillMaxSize().padding(start = 10.dp, end = 10.dp, top = 22.dp, bottom = 8.dp)) {
            Mini(DemoSite, 11f, weight = FontWeight.SemiBold)
            Spacer(Modifier.height(10.dp))
            // The field ends short of the bubble.
            MiniField(Icons.Outlined.Person, DemoEmail, focused = filled < 0.5f, filled = filled, Modifier.padding(end = 30.dp))
            Spacer(Modifier.height(6.dp))
            MiniField(Icons.Outlined.Lock, "••••••••••", focused = false, filled = filled, Modifier.padding(end = 30.dp))
            Spacer(Modifier.height(8.dp))
            MiniButton(Modifier.padding(end = 30.dp))
            Spacer(Modifier.height(18.dp))
            FillerLines(listOf(0.9f, 0.7f, 0.8f, 0.5f, 0.75f, 0.6f, 0.85f))
        }
    }
    // The bubble, at the phone's edge beside the field.
    val bubble = 30.dp
    val bubbleX = phoneX + phoneWidth - bubble - 6.dp
    // Level with the e-mail field (22 top + the site's line + 10).
    val bubbleY = 43.dp
    Box(
        Modifier
            .offset(x = bubbleX, y = bubbleY)
            .size(bubble)
            .graphicsLayer { scaleX = 1f + 0.9f * ring; scaleY = 1f + 0.9f * ring; alpha = 0.55f * (1f - ring) }
            .clip(CircleShape)
            .background(Palette.Accent),
    )
    Box(
        Modifier
            .offset(x = bubbleX, y = bubbleY)
            .size(bubble)
            .scale(1f - 0.12f * press)
            .shadow(6.dp, CircleShape)
            .clip(CircleShape)
            .background(AccentBrush),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Outlined.Key, null, tint = Color.White, modifier = Modifier.size(16.dp))
    }
    // The account list it opens.
    if (list > 0f) {
        val shape = RoundedCornerShape(10.dp)
        Column(
            Modifier
                .offset(x = bubbleX - 104.dp, y = bubbleY + bubble + 6.dp)
                .width(150.dp)
                .graphicsLayer {
                    alpha = list
                    val s = 0.85f + 0.15f * list
                    scaleX = s
                    scaleY = s
                    transformOrigin = TransformOrigin(0.85f, 0f)
                }
                .shadow(12.dp, shape)
                .clip(shape)
                .background(Palette.Raised)
                .border(1.dp, Palette.ink(0.10f), shape)
                .padding(5.dp),
        ) {
            AccountRow("A", DemoEmail, highlight = pick)
            AccountRow("A", "ada.work@example.com", highlight = 0f)
        }
    }
}

@Composable
private fun AccountRow(letter: String, email: String, highlight: Float) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(7.dp))
            .background(Palette.Accent.copy(alpha = 0.18f * highlight))
            .padding(horizontal = 5.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(Modifier.size(16.dp).clip(CircleShape).background(Palette.Accent.copy(alpha = 0.25f)), contentAlignment = Alignment.Center) {
            Mini(letter, 8f, color = Palette.AccentText, weight = FontWeight.SemiBold)
        }
        Mini(email, 8.5f, Modifier.weight(1f), weight = FontWeight.Medium)
    }
}

/** Notifications: a lock screen's clock and Keycove's renewal reminder dropping in under it. */
@Composable
private fun BoxScope.NotifyDemo() {
    val drop = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(250)
        drop.animateTo(1f, spring(dampingRatio = 0.62f, stiffness = Spring.StiffnessLow))
    }
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.height(18.dp))
        Mini("09:41", 46f, color = Palette.Text.copy(alpha = 0.9f), weight = FontWeight.Normal)
        Spacer(Modifier.height(22.dp))
        Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
            // An older one under it, for depth.
            Box(
                Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 14.dp)
                    .fillMaxWidth(0.9f)
                    .height(64.dp)
                    .clip(RoundedCornerShape(18.dp))
                    .background(Palette.Raised.copy(alpha = 0.55f)),
            )
            val shape = RoundedCornerShape(18.dp)
            Row(
                Modifier
                    .fillMaxWidth()
                    .graphicsLayer {
                        translationY = (1f - drop.value) * -60.dp.toPx()
                        alpha = drop.value.coerceIn(0f, 1f)
                    }
                    .shadow(10.dp, shape)
                    .clip(shape)
                    .background(Palette.Raised)
                    .border(1.dp, Palette.ink(0.10f), shape)
                    .padding(12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(Modifier.size(30.dp).clip(RoundedCornerShape(8.dp))) { Logo(30) }
                Column(Modifier.weight(1f)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Mini("Keycove", 11f, Modifier.weight(1f), weight = FontWeight.SemiBold)
                        Mini("09:00", 9.5f, color = Palette.Mute)
                    }
                    Spacer(Modifier.height(2.dp))
                    Mini(stringResource(R.string.onboard_demo_notify), 10.5f, color = Palette.Dim, maxLines = 2)
                }
            }
        }
    }
}

/** Passkeys: Android's "Sign in with a passkey" sheet sliding up, with Keycove and an account in it. */
@Composable
private fun BoxScope.PasskeyDemo() {
    val rise = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(250)
        rise.animateTo(1f, spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessLow))
    }
    Phone(188.dp, Modifier.align(Alignment.Center)) {
        Column(Modifier.fillMaxSize().padding(start = 10.dp, end = 10.dp, top = 22.dp)) {
            Mini(DemoSite, 11f, weight = FontWeight.SemiBold)
            Spacer(Modifier.height(10.dp))
            FillerLines(listOf(0.8f, 0.6f, 0.9f, 0.5f))
        }
        // The dimmed app under the sheet.
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.32f * rise.value.coerceIn(0f, 1f))))
        val shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp)
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .graphicsLayer { translationY = (1f - rise.value) * size.height }
                .clip(shape)
                .background(Palette.Raised)
                .border(1.dp, Palette.ink(0.10f), shape)
                .padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.size(26.dp, 4.dp).clip(CircleShape).background(Palette.ink(0.18f)))
            Spacer(Modifier.height(10.dp))
            Icon(Icons.Outlined.Fingerprint, null, tint = Palette.AccentText, modifier = Modifier.size(20.dp))
            Spacer(Modifier.height(4.dp))
            Mini(stringResource(R.string.passkey_sign_in_title), 11f, weight = FontWeight.SemiBold, maxLines = 2)
            Spacer(Modifier.height(10.dp))
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(Palette.Accent.copy(alpha = 0.14f))
                    .border(1.dp, Palette.Accent.copy(alpha = 0.4f), RoundedCornerShape(10.dp))
                    .padding(8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Logo(22)
                Column(Modifier.weight(1f)) {
                    Mini(DemoEmail, 9f, weight = FontWeight.SemiBold)
                    Mini("Keycove", 8f, color = Palette.Mute)
                }
            }
            Spacer(Modifier.height(8.dp))
            MiniButton()
        }
    }
}
