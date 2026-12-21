package dev.xacnio.keycove

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.drawable.Icon
import android.os.Build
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
 * The app icon's long-press menu: New login, Generator, Search, Lock, and with several profiles
 * one per profile. Each opens MainActivity with [EXTRA] naming where to go; the open vault takes
 * it from [Shortcuts.pending] (after unlocking, when it was locked). A profile's opens Keycove in
 * that profile, switched to as the profile menu does (its unlock screen: the lock is never skipped).
 */
object Shortcuts {
    const val ACTION = "dev.xacnio.keycove.SHORTCUT"
    const val EXTRA = "open"
    const val LOCK = "lock"

    /** The renewals list (a renewal notification's tap). */
    const val RENEWALS = "audit:renewal"

    /** A profile's shortcut: its route and its id are this and the profile's id. */
    private const val PROFILE = "profile:"

    private val _pending = MutableStateFlow<String?>(null)

    /** A route the vault should open (`new:login`, `tab:generator`, `tab:search`), once. */
    val pending: StateFlow<String?> = _pending

    fun consume() {
        _pending.value = null
    }

    /** What of the profiles the shortcuts show, as last published (null before the app's start publishes). */
    private var published: List<Triple<String, String, UInt>>? = null

    private fun shown(): List<Triple<String, String, UInt>> =
        Profiles.list.value.takeIf { it.size > 1 }.orEmpty().map { Triple(it.id, it.name, it.color) }

    /**
     * Publishes the shortcuts (in the phone's language) for the launcher. No activity is named:
     * the system gives them the enabled launcher entry, whichever app icon that is ([AppIcons]).
     *
     * The order (the launcher shows the lowest rank nearest the icon, and many show only four):
     * New login and Generator, then the profiles in the list's order, then Search and Lock (the
     * vault's home has search at the top, and Lock has its Quick Settings tile), so a launcher that shows
     * four still shows two profiles. The four actions always stay; when the launcher allows fewer
     * shortcuts than them plus every profile, the profiles at the end of the list are left out.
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
            // The name is the person's own: never translated.
            shortcut(context, PROFILE + id, PROFILE + id, name, IconCompat.createWithBitmap(dot(color, size)))
        }
        val shortcuts = (first + forProfiles + last).mapIndexed { rank, builder -> builder.setRank(rank).build() }
        runCatching { ShortcutManagerCompat.setDynamicShortcuts(context, shortcuts) }
        published = profiles
    }

    /** After the profile list was read again: publishes once more when a shortcut would show something else. */
    @Synchronized
    fun profilesChanged(context: Context) {
        val last = published ?: return
        if (shown() != last) publish(context)
    }

    /**
     * A removed profile: its shortcut goes, and one pinned to the home screen is greyed out with
     * [R.string.profile_shortcut_removed] (one tapped anyway opens Keycove as usual). Profile ids
     * are random and never given again, so it stays disabled for good.
     */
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
                Intent(context, MainActivity::class.java)
                    .setAction(ACTION)
                    .putExtra(EXTRA, route)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            )

    /** A profile's badge as a shortcut icon: a round dot in its colour. */
    private fun dot(color: UInt, size: Int): Bitmap {
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = (0xFF000000.toInt() or color.toInt()) }
        Canvas(bitmap).drawCircle(size / 2f, size / 2f, size * 0.42f, paint)
        return bitmap
    }

    /**
     * Takes a shortcut's intent: Lock locks at once, a profile's switches to it (or just opens, when
     * it is the open one or no longer there), anything else waits for the open vault.
     */
    fun handle(context: Context, intent: Intent?) {
        if (intent?.action != ACTION) return
        val route = intent.getStringExtra(EXTRA) ?: return
        intent.action = null
        if (route == LOCK) {
            if (uniffi.keycove_mobile.isUnlocked()) Session.lock()
            return
        }
        if (route.startsWith(PROFILE)) {
            // Opened again from Recents: the switch was made then, and may since have been undone.
            if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
            val id = route.removePrefix(PROFILE)
            val app = context.applicationContext
            when {
                id == Profiles.activeId -> Unit
                Profiles.list.value.none { it.id == id } -> profileRemoved(app, id)
                // As the profile menu switches: the open vault locks, and the profile's unlock screen shows.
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

/**
 * A Quick Settings tile that locks the vault: on while the vault is open, off (and doing nothing)
 * while it is locked.
 */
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
        /** Asks the system to read the tile again (after locking or unlocking). */
        fun refresh(context: Context) {
            runCatching { requestListeningState(context, ComponentName(context, LockTileService::class.java)) }
        }
    }
}

/**
 * Quick Settings ("Keycove", with the mark): the password list as a bottom sheet over the app in front
 * ([dev.xacnio.keycove.accessibility.QuickPickActivity]), for forms autofill doesn't reach.
 */
class PasswordsTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        val tile = qsTile ?: return
        tile.state = Tile.STATE_INACTIVE
        // Keycove's name and mark, not a generic "Passwords" key that reads like the system's own.
        tile.label = getString(R.string.app_name)
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = null
        tile.icon = Icon.createWithResource(this, R.drawable.ic_logo)
        tile.updateTile()
    }

    override fun onClick() {
        super.onClick()
        // On the lock screen the phone is unlocked first; the vault asks for itself in the sheet.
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
