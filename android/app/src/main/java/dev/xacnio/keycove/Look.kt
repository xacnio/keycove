package dev.xacnio.keycove

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import android.os.Build
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.ui.home.Kinds
import uniffi.keycove_mobile.LookChoices
import uniffi.keycove_mobile.LookColor
import uniffi.keycove_mobile.LookPalette
import uniffi.keycove_mobile.SyncLook
import uniffi.keycove_mobile.acceptRemoteLook
import uniffi.keycove_mobile.defaultHiddenKinds
import uniffi.keycove_mobile.isPlainFileName
import uniffi.keycove_mobile.kindHidden as libraryKindHidden
import uniffi.keycove_mobile.lookChoices
import uniffi.keycove_mobile.lookClouds
import uniffi.keycove_mobile.lookPalette
import uniffi.keycove_mobile.lookPhotoFile
import uniffi.keycove_mobile.lookWallpaper
import uniffi.keycove_mobile.pictureExtension
import uniffi.keycove_mobile.setTechnicalHidden
import uniffi.keycove_mobile.technicalHidden
import java.io.File

/**
 * The look, the same choices as on the desktop: an accent colour and what lies behind the
 * screens (colour clouds, a picture that comes with Keycove, or one of the person's own).
 *
 * It travels to the vault's other devices with the vault's sync unless [sync] is off (see `CloudSync`):
 * the newest change wins, by [Choice.changedAt].
 */
object Look {
    /** The choices and defaults, the library's (the same on every device). */
    private val choices: LookChoices by lazy { lookChoices() }

    /** (id kept in the settings, colour 0xRRGGBB), in the settings' order. */
    val ACCENTS: List<Pair<String, Int>> by lazy { choices.accents.map { it.id to it.color.rgb.toInt() } }

    /** The colour clouds' ids. */
    val BACKDROPS: List<String> get() = choices.backdrops

    /** The pictures that come with Keycove (assets/backgrounds/<id>.jpg). */
    val PHOTOS: List<String> get() = choices.photos

    private val CUSTOM_PREFIX: String get() = choices.customPrefix
    private val MAX_PICTURE: Long get() = choices.maxPicture.toLong()

    /** [blur] and [dim]: how much a picture is blurred and darkened, in percent (the desktop's). */
    data class Choice(
        val accent: String,
        val wallpaper: String,
        val changedAt: Long,
        val blur: Int = 0,
        val dim: Int = DEFAULT_DIM,
        /** Item kinds hidden from the category list and the add menu; null = never set (the
         *  default: the technical kinds hidden). Synced with the rest of the look. */
        val hiddenKinds: List<String>? = null,
    )

    /** The veil a picture always had before it could be set. */
    val DEFAULT_DIM: Int get() = choices.defaultDim.toInt()

    private lateinit var app: Context

    var choice by mutableStateOf(Choice(choices.defaultAccent, choices.defaultBackdrop, 0))
        private set

    /** Bumped when a picture's bytes change under the same name, so it is drawn again. */
    var pictureVersion by mutableStateOf(0)
        private set

    /** Dark (the default), light, or as the system's: this phone's own choice, not synced (as on the desktop). */
    val THEMES = listOf("dark", "light", "system")

    var theme by mutableStateOf("dark")
        private set

    /** Whether the system is in its light mode; [dev.xacnio.keycove.ui.KeycoveTheme] keeps it current. */
    var systemLight by mutableStateOf(false)

    /** Whether the light colours are in use. Reading it in a composable redraws on change. */
    val light: Boolean get() = theme == "light" || (theme == "system" && systemLight)

    fun chooseTheme(next: String) {
        if (next !in THEMES) return
        theme = next
        Session.prefs().edit().putString("look_theme", next).apply()
    }

    /**
     * "Group accounts of the same site": a site's logins sit under one row that opens in place in
     * the lists (on by default). This phone's own choice, every profile's; not synced (the synced
     * look carries no list choices).
     */
    var groupSites by mutableStateOf(true)
        private set

    fun chooseGroupSites(on: Boolean) {
        groupSites = on
        Session.prefs().edit().putBoolean(GROUP_SITES, on).apply()
    }

    private const val GROUP_SITES = "list_group_sites"

    /**
     * "Hide empty categories": kinds with no items stay out of the category list (on by default
     * here). This phone's own choice, every profile's; not synced. The kinds hidden on purpose
     * ([kindHidden]) stay out either way.
     */
    var hideEmptyKinds by mutableStateOf(true)
        private set

    fun chooseHideEmptyKinds(on: Boolean) {
        hideEmptyKinds = on
        Session.prefs().edit().putBoolean(HIDE_EMPTY_KINDS, on).apply()
    }

    private const val HIDE_EMPTY_KINDS = "list_hide_empty_kinds"

    /** Whether the look goes to (and comes from) the vault's other devices. */
    var sync: Boolean
        get() = Profiles.vaultPrefs().getBoolean("look_sync", true)
        set(value) {
            Profiles.vaultPrefs().edit().putBoolean("look_sync", value).apply()
            if (value) CloudSync.soon()
        }

    fun init(context: Context) {
        app = context.applicationContext
        // The theme is the phone's (every profile's); the rest of the look is the vault's.
        theme = Session.prefs().getString("look_theme", null)?.takeIf { it in THEMES } ?: "dark"
        groupSites = Session.prefs().getBoolean(GROUP_SITES, true)
        hideEmptyKinds = Session.prefs().getBoolean(HIDE_EMPTY_KINDS, true)
        load()
    }

    /** The active profile's look, read again after switching profiles. */
    fun load() {
        val prefs = Profiles.vaultPrefs()
        pictureVersion++
        choice = Choice(
            prefs.getString("look_accent", null) ?: choices.defaultAccent,
            prefs.getString("look_wallpaper", null) ?: choices.defaultBackdrop,
            prefs.getLong("look_changed_at", 0),
            prefs.getInt("look_blur", 0),
            prefs.getInt("look_dim", DEFAULT_DIM),
            if (prefs.contains("look_hidden")) {
                (prefs.getString("look_hidden", "") ?: "").split(",").filter { it.isNotEmpty() }
            } else {
                null
            },
        )
    }

    private fun store(next: Choice) {
        // The watch shows the accent too.
        if (next.accent != choice.accent) WatchSync.changed()
        choice = next
        val edit = Profiles.vaultPrefs().edit()
            .putString("look_accent", next.accent)
            .putString("look_wallpaper", next.wallpaper)
            .putLong("look_changed_at", next.changedAt)
            .putInt("look_blur", next.blur)
            .putInt("look_dim", next.dim)
        if (next.hiddenKinds == null) edit.remove("look_hidden") else edit.putString("look_hidden", next.hiddenKinds.joinToString(","))
        edit.apply()
    }

    /** Whether the technical kinds are hidden (every one of them is: the settings switch). The
     *  default (never set) hides them, so most people never see them. The library's rule. */
    val hideTechnical: Boolean get() = technicalHidden(choice.hiddenKinds)

    /** The switch: hides or shows every technical kind, keeping the list's other entries. */
    fun setHideTechnical(on: Boolean) {
        val current = choice.hiddenKinds
        val next = setTechnicalHidden(current, on)
        if (next == (current ?: defaultHiddenKinds())) return
        store(choice.copy(hiddenKinds = next, changedAt = System.currentTimeMillis()))
        CloudSync.soon()
    }

    private var hiddenOf: List<String>? = null
    private var hiddenRead = false
    private var hiddenSet: Set<String> = emptySet()

    /** Whether the kind [kind] (`server`, `ssh_key`, …) is left out of the category list and the
     *  add menu: per kind, as a synced list may hide only some. */
    fun kindHidden(kind: String): Boolean {
        val list = choice.hiddenKinds
        synchronized(this) {
            if (!hiddenRead || list != hiddenOf) {
                hiddenSet = Kinds.all.map { it.kind }.filter { libraryKindHidden(list, it) }.toSet()
                hiddenOf = list
                hiddenRead = true
            }
            return kind in hiddenSet
        }
    }

    fun setAccent(id: String) {
        if (id == choice.accent) return
        store(choice.copy(accent = id, changedAt = System.currentTimeMillis()))
        CloudSync.soon()
    }

    /** The accent as 0xRRGGBB, for the watch (which draws it on its dark theme). */
    val accentRgb: UInt get() = (ACCENTS.firstOrNull { it.first == choice.accent } ?: ACCENTS.firstOrNull())?.second?.toUInt() ?: 0u

    fun setWallpaper(id: String) {
        if (id == choice.wallpaper) return
        store(choice.copy(wallpaper = id, changedAt = System.currentTimeMillis()))
        CloudSync.soon()
    }

    /** Blur and darkening of a picture, as a slider moves; [done] when it is let go (then it syncs). */
    fun setPictureLook(blur: Int, dim: Int, done: Boolean) {
        val next = choice.copy(blur = blur.coerceIn(0, 100), dim = dim.coerceIn(0, 100))
        if (next != choice) store(next.copy(changedAt = System.currentTimeMillis()))
        if (done) CloudSync.soon()
    }

    /** Copies a picture the person picked and shows it. Returns an error to show, or null. */
    fun choosePicture(uri: Uri): String? {
        val bytes = try {
            app.contentResolver.openInputStream(uri)?.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    out.write(buffer, 0, read)
                    if (out.size() > MAX_PICTURE) return app.getString(R.string.picture_too_large)
                }
                out.toByteArray()
            } ?: return app.getString(R.string.picture_unreadable)
        } catch (_: Exception) {
            return app.getString(R.string.picture_unreadable)
        }
        val extension = extensionOf(bytes) ?: return app.getString(R.string.picture_unknown)
        val name = "$CUSTOM_PREFIX${System.currentTimeMillis()}.$extension"
        if (!savePicture(name, bytes)) return app.getString(R.string.picture_unreadable)
        setWallpaper("custom:$name")
        return null
    }

    // ---- Colours ----

    private var paletteKey: Pair<String, Boolean>? = null
    private var paletteCache: LookPalette? = null

    /** The accent's colours on the theme in use, the library's (read again when either changes). */
    private fun palette(): LookPalette {
        // Read here, so a composable reading a colour redraws when the accent or the theme changes.
        val key = choice.accent to light
        synchronized(this) {
            paletteCache?.takeIf { paletteKey == key }?.let { return it }
            return lookPalette(key.first, key.second).also {
                paletteCache = it
                paletteKey = key
            }
        }
    }

    private fun LookColor.color() = Color((0xFF shl 24) or rgb.toInt())

    val accent: Color get() = palette().accent.color()
    val accentEnd: Color get() = palette().accentEnd.color()
    /** Light enough to read on the dark theme; dark enough on the light one. */
    val accentText: Color get() = palette().accentText.color()

    /** The base of the clouds, from the top left: the accent, greyed and dark (pale on the light theme). */
    val glow: Color get() = palette().glow.color()

    /** A deeper (on the light theme paler) accent for filled areas (containers). */
    val container: Color get() = palette().container.color()

    /** By (backdrop, accent): the settings show every backdrop at once. */
    private val cloudsCache = HashMap<Pair<String, String>, List<Cloud>>()

    /**
     * The clouds of a backdrop: (centre as a fraction of the screen, radius as a fraction of
     * the longer side, colour, strength at the centre), as the library lays them out.
     */
    fun clouds(backdrop: String): List<Cloud> {
        val key = backdrop to choice.accent
        synchronized(this) {
            cloudsCache[key]?.let { return it }
            if (cloudsCache.size > 32) cloudsCache.clear()
            return lookClouds(backdrop, key.second)
                .map { Cloud(it.x.toFloat(), it.y.toFloat(), it.radius.toFloat(), it.color.color(), it.strength.toFloat()) }
                .also { cloudsCache[key] = it }
        }
    }

    data class Cloud(val x: Float, val y: Float, val radius: Float, val color: Color, val strength: Float)

    // ---- Pictures ----

    sealed interface Wallpaper {
        data class Clouds(val backdrop: String) : Wallpaper
        data class Photo(val id: String) : Wallpaper
        data class Custom(val name: String) : Wallpaper
    }

    private var wallpaperKey: String? = null
    private var wallpaperCache: Wallpaper? = null

    /** "aurora", "photo:nebula", "custom:background-…jpg", read as every device reads it (an
     *  unknown one is the default clouds). */
    fun wallpaperOf(id: String): Wallpaper = synchronized(this) {
        wallpaperCache?.takeIf { wallpaperKey == id }?.let { return it }
        val read = lookWallpaper(id)
        when (read.kind) {
            "photo" -> Wallpaper.Photo(read.name)
            "custom" -> Wallpaper.Custom(read.name)
            else -> Wallpaper.Clouds(read.name)
        }.also {
            wallpaperCache = it
            wallpaperKey = id
        }
    }

    val wallpaper: Wallpaper get() = wallpaperOf(choice.wallpaper)

    /** A file name with no folder in it, so a setting from elsewhere can't point outside. */
    private fun plainName(name: String) = isPlainFileName(name)

    /** The active profile's own pictures. */
    private fun folder() = Profiles.file("backgrounds").apply { mkdirs() }

    fun pictureFile(name: String): File? = if (plainName(name)) File(folder(), name) else null

    /** Writes a picture under its name and keeps only the newest. */
    fun savePicture(name: String, bytes: ByteArray): Boolean {
        val file = pictureFile(name) ?: return false
        return try {
            val temp = File(folder(), "$name.part")
            temp.writeBytes(bytes)
            if (!temp.renameTo(file)) {
                file.delete()
                temp.renameTo(file)
            }
            folder().listFiles()?.forEach { if (it.name.startsWith(CUSTOM_PREFIX) && it.name != name) it.delete() }
            pictureVersion++
            true
        } catch (_: Exception) {
            false
        }
    }

    /** The picture to draw, scaled down to about [maxSide] pixels. */
    fun loadBitmap(wallpaper: Wallpaper, maxSide: Int): Bitmap? = try {
        val bytes = when (wallpaper) {
            // Each has a light version for the light theme: a white veil over a dark picture
            // only turns it grey.
            is Wallpaper.Photo -> app.assets.open("backgrounds/${lookPhotoFile(wallpaper.id, light)}").use { it.readBytes() }
            is Wallpaper.Custom -> pictureFile(wallpaper.name)?.takeIf { it.isFile }?.readBytes()
            is Wallpaper.Clouds -> null
        }
        bytes?.let {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(it, 0, it.size, bounds)
            var sample = 1
            while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= maxSide) sample *= 2
            BitmapFactory.decodeByteArray(it, 0, it.size, BitmapFactory.Options().apply { inSampleSize = sample })
        }
    } catch (_: Exception) {
        null
    }

    /** The extension to keep a picture under, by its first bytes; null for one Keycove doesn't
     *  take. HEIC only from Android 9, which can show it. */
    private fun extensionOf(bytes: ByteArray): String? =
        pictureExtension(bytes.copyOf(minOf(bytes.size, 64)))
            ?.takeIf { it != "heic" || Build.VERSION.SDK_INT >= Build.VERSION_CODES.P }

    // ---- Sync ----

    /** This device's look as the sync carries it. */
    fun syncLook(): SyncLook {
        val choice = choice
        return SyncLook(
            accent = choice.accent,
            wallpaper = choice.wallpaper,
            changedAt = choice.changedAt,
            pictureSha256 = null,
            pictureBlur = choice.blur.coerceIn(0, 100).toUByte(),
            pictureDim = choice.dim.coerceIn(0, 100).toUByte(),
            hiddenKinds = choice.hiddenKinds,
            // The never-save list is the vault's now (`autofill.NeverSave`), not the look's.
            neverSave = null,
        )
    }

    /**
     * Takes another device's look (its picture already saved, if it has one), as the library
     * accepts it: unknown ids fall back, and without its picture ([pictureReady] false) this
     * device's background stays; fields from before they synced keep this device's.
     */
    fun adopt(remote: SyncLook, pictureReady: Boolean) {
        val taken = acceptRemoteLook(remote, syncLook(), pictureReady)
        store(
            Choice(
                taken.accent, taken.wallpaper, taken.changedAt,
                taken.pictureBlur?.toInt() ?: choice.blur, taken.pictureDim?.toInt() ?: choice.dim,
                taken.hiddenKinds,
            ),
        )
    }

    /** The look here counts as changed at [at]: one chosen before the look synced. */
    fun markChanged(at: Long) {
        store(choice.copy(changedAt = at))
    }
}
