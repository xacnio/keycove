// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

/** Accent and background. Synced unless [sync] is off; newest [Choice.changedAt] wins. */
object Look {
    private val choices: LookChoices by lazy { lookChoices() }

    /** (stored id, 0xRRGGBB), in settings order. */
    val ACCENTS: List<Pair<String, Int>> by lazy { choices.accents.map { it.id to it.color.rgb.toInt() } }

    val BACKDROPS: List<String> get() = choices.backdrops

    /** Bundled pictures, assets/backgrounds/<id>.jpg. */
    val PHOTOS: List<String> get() = choices.photos

    private val CUSTOM_PREFIX: String get() = choices.customPrefix
    private val MAX_PICTURE: Long get() = choices.maxPicture.toLong()

    /** [blur] and [dim] in percent. */
    data class Choice(
        val accent: String,
        val wallpaper: String,
        val changedAt: Long,
        val blur: Int = 0,
        val dim: Int = DEFAULT_DIM,
        /** Kinds hidden from the category list and add menu; null = never set (technical kinds hidden). */
        val hiddenKinds: List<String>? = null,
    )

    val DEFAULT_DIM: Int get() = choices.defaultDim.toInt()

    private lateinit var app: Context

    var choice by mutableStateOf(Choice(choices.defaultAccent, choices.defaultBackdrop, 0))
        private set

    /** Bumped when a picture's bytes change under the same name. */
    var pictureVersion by mutableStateOf(0)
        private set

    /** Per phone, not synced. */
    val THEMES = listOf("dark", "light", "system")

    var theme by mutableStateOf("dark")
        private set

    /** Kept current by [dev.xacnio.keycove.ui.KeycoveTheme]. */
    var systemLight by mutableStateOf(false)

    val light: Boolean get() = theme == "light" || (theme == "system" && systemLight)

    fun chooseTheme(next: String) {
        if (next !in THEMES) return
        theme = next
        Session.prefs().edit().putString("look_theme", next).apply()
    }

    /** Per phone, all profiles; not synced. */
    var groupSites by mutableStateOf(true)
        private set

    fun chooseGroupSites(on: Boolean) {
        groupSites = on
        Session.prefs().edit().putBoolean(GROUP_SITES, on).apply()
    }

    private const val GROUP_SITES = "list_group_sites"

    /** Per phone, all profiles; not synced. Kinds in [kindHidden] stay out either way. */
    var hideEmptyKinds by mutableStateOf(true)
        private set

    fun chooseHideEmptyKinds(on: Boolean) {
        hideEmptyKinds = on
        Session.prefs().edit().putBoolean(HIDE_EMPTY_KINDS, on).apply()
    }

    private const val HIDE_EMPTY_KINDS = "list_hide_empty_kinds"

    var sync: Boolean
        get() = Profiles.vaultPrefs().getBoolean("look_sync", true)
        set(value) {
            Profiles.vaultPrefs().edit().putBoolean("look_sync", value).apply()
            if (value) CloudSync.soon()
        }

    fun init(context: Context) {
        app = context.applicationContext
        // Theme is per phone; the rest is per vault.
        theme = Session.prefs().getString("look_theme", null)?.takeIf { it in THEMES } ?: "dark"
        groupSites = Session.prefs().getBoolean(GROUP_SITES, true)
        hideEmptyKinds = Session.prefs().getBoolean(HIDE_EMPTY_KINDS, true)
        load()
    }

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

    /** Null (never set) hides them too. */
    val hideTechnical: Boolean get() = technicalHidden(choice.hiddenKinds)

    /** Toggles every technical kind, keeping the list's other entries. */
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

    /** Per kind: a synced list may hide only some. */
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

    /** 0xRRGGBB for the watch. */
    val accentRgb: UInt get() = (ACCENTS.firstOrNull { it.first == choice.accent } ?: ACCENTS.firstOrNull())?.second?.toUInt() ?: 0u

    fun setWallpaper(id: String) {
        if (id == choice.wallpaper) return
        store(choice.copy(wallpaper = id, changedAt = System.currentTimeMillis()))
        CloudSync.soon()
    }

    /** [done] on release, which triggers a sync. */
    fun setPictureLook(blur: Int, dim: Int, done: Boolean) {
        val next = choice.copy(blur = blur.coerceIn(0, 100), dim = dim.coerceIn(0, 100))
        if (next != choice) store(next.copy(changedAt = System.currentTimeMillis()))
        if (done) CloudSync.soon()
    }

    /** Returns an error to show, or null. */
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

    private var paletteKey: Pair<String, Boolean>? = null
    private var paletteCache: LookPalette? = null

    private fun palette(): LookPalette {
        // Read here so composables reading a colour recompose on accent or theme change.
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
    val accentText: Color get() = palette().accentText.color()

    val glow: Color get() = palette().glow.color()

    val container: Color get() = palette().container.color()

    /** Keyed by (backdrop, accent): settings show every backdrop at once. */
    private val cloudsCache = HashMap<Pair<String, String>, List<Cloud>>()

    /** Centre as a fraction of the screen, radius as a fraction of the longer side. */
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

    sealed interface Wallpaper {
        data class Clouds(val backdrop: String) : Wallpaper
        data class Photo(val id: String) : Wallpaper
        data class Custom(val name: String) : Wallpaper
    }

    private var wallpaperKey: String? = null
    private var wallpaperCache: Wallpaper? = null

    /** "aurora", "photo:nebula", "custom:background-…jpg"; unknown ids give the default. */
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

    /** Rejects folder parts so a synced setting can't point outside. */
    private fun plainName(name: String) = isPlainFileName(name)

    private fun folder() = Profiles.file("backgrounds").apply { mkdirs() }

    fun pictureFile(name: String): File? = if (plainName(name)) File(folder(), name) else null

    /** Keeps only the newest picture. */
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

    fun loadBitmap(wallpaper: Wallpaper, maxSide: Int): Bitmap? = try {
        val bytes = when (wallpaper) {
            // Light variant for the light theme: a white veil over a dark picture only turns it grey.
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

    /** By magic bytes; null if unsupported. HEIC only from Android 9. */
    private fun extensionOf(bytes: ByteArray): String? =
        pictureExtension(bytes.copyOf(minOf(bytes.size, 64)))
            ?.takeIf { it != "heic" || Build.VERSION.SDK_INT >= Build.VERSION_CODES.P }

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
            // Never-save lives in the vault (`autofill.NeverSave`).
            neverSave = null,
        )
    }

    /** Unknown ids fall back; without its picture ([pictureReady] false) the local background stays. */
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

    /** For a look chosen before look sync existed. */
    fun markChanged(at: Long) {
        store(choice.copy(changedAt = at))
    }
}

/** A site's icon, never larger than it is drawn: a tiny file can unpack to hundreds of megabytes. */
fun decodeIcon(bytes: ByteArray): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 256) sample *= 2
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
}
