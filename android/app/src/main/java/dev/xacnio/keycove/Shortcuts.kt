// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.widget.Toast
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import dev.xacnio.keycove.ui.Toaster
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Where shortcuts and our own notifications land. Not exported, unlike [MainActivity]: another app
 * can't lock the vault, switch profiles or open a screen with it.
 */
class ShortcutActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Shortcuts.handle(this, intent)
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP))
        finish()
    }
}

/** Launcher shortcuts. A profile's shortcut switches and always shows its unlock screen. */
object Shortcuts {
    const val ACTION = "dev.xacnio.keycove.SHORTCUT"
    const val EXTRA = "open"
    const val LOCK = "lock"

    /** Target of a renewal notification tap. */
    const val RENEWALS = "audit:renewal"

    private const val PROFILE = "profile:"

    private val _pending = MutableStateFlow<String?>(null)

    /** Consumed once by the open vault (after unlocking if needed). */
    val pending: StateFlow<String?> = _pending

    fun consume() {
        _pending.value = null
    }

    /** Null before the first publish. */
    private var published: List<Triple<String, String, UInt>>? = null

    private fun shown(): List<Triple<String, String, UInt>> =
        Profiles.list.value.takeIf { it.size > 1 }.orEmpty().map { Triple(it.id, it.name, it.color) }

    /**
     * No activity is named: the system uses the enabled launcher alias ([AppIcons]). Launchers put the
     * lowest rank nearest the icon and many show only four, so profiles sit between the two action
     * pairs; when space runs out, the last profiles are dropped.
     */
    @Synchronized
    fun publish(context: Context) {
        val profiles = shown()
        val action = { id: String, route: String, label: Int, icon: Int ->
            shortcut(context, id, route, context.getString(label), IconCompat.createWithResource(context, icon))
        }
        val first = listOf(
            action("new_login", "new:login", R.string.shortcut_new_login, android.R.drawable.ic_input_add),
            action("generator", "tab:generator", R.string.shortcut_generator, android.R.drawable.ic_menu_rotate),
        )
        val last = listOf(
            action("search", "tab:search", R.string.shortcut_search, android.R.drawable.ic_menu_search),
            action("lock", LOCK, R.string.shortcut_lock, android.R.drawable.ic_lock_lock),
        )
        val room = runCatching { ShortcutManagerCompat.getMaxShortcutCountPerActivity(context) }.getOrDefault(4)
        val size = runCatching { ShortcutManagerCompat.getIconMaxWidth(context) }.getOrDefault(0).coerceIn(96, 256)
        val forProfiles = profiles.take((room - first.size - last.size).coerceAtLeast(0)).map { (id, name, color) ->
            // User-given name: never translated.
            shortcut(context, PROFILE + id, PROFILE + id, name, IconCompat.createWithBitmap(dot(color, size)))
        }
        val shortcuts = (first + forProfiles + last).mapIndexed { rank, builder -> builder.setRank(rank).build() }
        runCatching { ShortcutManagerCompat.setDynamicShortcuts(context, shortcuts) }
        published = profiles
    }

    /** Republishes only when a shortcut would change. */
    @Synchronized
    fun profilesChanged(context: Context) {
        val last = published ?: return
        if (shown() != last) publish(context)
    }

    /** Profile ids are never reused, so a pinned shortcut stays disabled for good. */
    fun profileRemoved(context: Context, id: String) {
        runCatching {
            ShortcutManagerCompat.disableShortcuts(context, listOf(PROFILE + id), context.getString(R.string.profile_shortcut_removed))
        }
    }

    private fun shortcut(context: Context, id: String, route: String, label: String, icon: IconCompat) =
        ShortcutInfoCompat.Builder(context, id)
            .setShortLabel(label)
            .setIcon(icon)
            .setIntent(
                intent(context, route),
            )

    fun intent(context: Context, route: String): Intent =
        Intent(context, ShortcutActivity::class.java).setAction(ACTION).putExtra(EXTRA, route).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    private fun dot(color: UInt, size: Int): Bitmap {
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = (0xFF000000.toInt() or color.toInt()) }
        Canvas(bitmap).drawCircle(size / 2f, size / 2f, size * 0.42f, paint)
        return bitmap
    }

    /** Lock locks at once, a profile switches, anything else waits for the open vault. */
    fun handle(context: Context, intent: Intent?) {
        if (intent?.action != ACTION) return
        val route = intent.getStringExtra(EXTRA) ?: return
        intent.action = null
        if (route == LOCK) {
            if (uniffi.keycove_mobile.isUnlocked()) Session.lock()
            return
        }
        if (route.startsWith(PROFILE)) {
            // Relaunched from Recents: the switch already happened and may have been undone since.
            if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
            val id = route.removePrefix(PROFILE)
            val app = context.applicationContext
            when {
                id == Profiles.activeId -> Unit
                Profiles.list.value.none { it.id == id } -> profileRemoved(app, id)
                else -> Profiles.switchTo(id) { error ->
                    if (!error.isNullOrEmpty()) {
                        if (Toaster.hosted) Toaster.show(error) else Toast.makeText(app, error, Toast.LENGTH_SHORT).show()
                    }
                }
            }
            return
        }
        _pending.value = route
    }
}

/** Locks the vault; inactive while locked. */
class LockTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        show()
    }

    override fun onClick() {
        super.onClick()
        if (uniffi.keycove_mobile.isUnlocked()) Session.lock()
        show()
    }

    private fun show() {
        val tile = qsTile ?: return
        val open = uniffi.keycove_mobile.isUnlocked()
        tile.state = if (open) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.label = getString(R.string.tile_lock)
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = getString(if (open) R.string.tile_open else R.string.tile_locked)
        tile.icon = Icon.createWithResource(this, R.drawable.ic_tile_lock)
        tile.updateTile()
    }

    companion object {
        fun refresh(context: Context) {
            runCatching { requestListeningState(context, ComponentName(context, LockTileService::class.java)) }
        }
    }
}

/** Opens [dev.xacnio.keycove.accessibility.QuickPickActivity] for forms autofill can't reach. */
class PasswordsTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        val tile = qsTile ?: return
        tile.state = Tile.STATE_INACTIVE
        tile.label = getString(R.string.app_name)
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = null
        tile.icon = Icon.createWithResource(this, R.drawable.ic_logo)
        tile.updateTile()
    }

    override fun onClick() {
        super.onClick()
        // The phone unlocks first; the vault asks for itself in the sheet.
        if (isLocked) unlockAndRun { open() } else open()
    }

    @android.annotation.SuppressLint("StartActivityAndCollapseDeprecated")
    private fun open() {
        val intent = dev.xacnio.keycove.accessibility.QuickPickActivity.intent(this)
        if (Build.VERSION.SDK_INT >= 34) {
            val pending = android.app.PendingIntent.getActivity(
                this, 0, intent, android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT,
            )
            startActivityAndCollapse(pending)
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
