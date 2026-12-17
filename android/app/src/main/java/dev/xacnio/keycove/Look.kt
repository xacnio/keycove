package dev.xacnio.keycove

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.core.graphics.ColorUtils
import dev.xacnio.keycove.sync.CloudSync
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/**
 * The look, the same choices as on the desktop: an accent colour and what lies behind the
 * screens (colour clouds, a picture that comes with Keycove, or one of the person's own).
 *
 * It travels to the vault's other devices through Drive unless [sync] is off (see `CloudSync`):
 * the newest change wins, by [Choice.changedAt].
 */
object Look {
    /** (id kept in the settings, colour): the desktop's `theme::ACCENTS`, in the same order. */
    val ACCENTS = listOf(
        "indigo" to 0x7262ff, "blue" to 0x3b82f6, "cyan" to 0x06b6d4, "green" to 0x22c55e,
        "amber" to 0xf59e0b, "orange" to 0xf97316, "pink" to 0xec4899, "red" to 0xef4444,
    )

    /** The colour clouds: the desktop's `theme::Backdrop`. */
    val BACKDROPS = listOf("violet", "aurora", "ocean", "sunset", "forest", "plain")

    /** The pictures that come with Keycove (assets/backgrounds/<id>.jpg): `theme::PHOTOS`. */
    val PHOTOS = listOf("nebula", "ocean", "dusk", "aurora")

    private const val CUSTOM_PREFIX = "background-"
    private const val MAX_PICTURE = 25L * 1024 * 1024

    /** [blur] and [dim]: how much a picture is blurred and darkened, in percent (the desktop's). */
    data class Choice(val accent: String, val wallpaper: String, val changedAt: Long, val blur: Int = 0, val dim: Int = DEFAULT_DIM)

    /** The veil a picture always had before it could be set. */
    const val DEFAULT_DIM = 50

    private lateinit var app: Context

    var choice by mutableStateOf(Choice("indigo", "violet", 0))
        private set

    /** Bumped when a picture's bytes change under the same name, so it is drawn again. */
    var pictureVersion by mutableStateOf(0)
        private set

    /** Whether the look goes to (and comes from) the vault's other devices. */
    var sync: Boolean
        get() = Session.prefs().getBoolean("look_sync", true)
        set(value) {
            Session.prefs().edit().putBoolean("look_sync", value).apply()
            if (value) CloudSync.soon()
        }

    fun init(context: Context) {
        app = context.applicationContext
        val prefs = Session.prefs()
        choice = Choice(
            prefs.getString("look_accent", null) ?: "indigo",
            prefs.getString("look_wallpaper", null) ?: "violet",
            prefs.getLong("look_changed_at", 0),
            prefs.getInt("look_blur", 0),
            prefs.getInt("look_dim", DEFAULT_DIM),
        )
    }

    private fun store(next: Choice) {
        choice = next
        Session.prefs().edit()
            .putString("look_accent", next.accent)
            .putString("look_wallpaper", next.wallpaper)
            .putLong("look_changed_at", next.changedAt)
            .putInt("look_blur", next.blur)
            .putInt("look_dim", next.dim)
            .apply()
    }

    fun setAccent(id: String) {
        if (id == choice.accent) return
        store(choice.copy(accent = id, changedAt = System.currentTimeMillis()))
        CloudSync.soon()
    }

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

    private fun accentArgb(): Int {
        val rgb = ACCENTS.firstOrNull { it.first == choice.accent }?.second ?: ACCENTS[0].second
        return (0xFF shl 24) or rgb
    }

    /** The accent moved in hue, saturation and lightness, like the desktop's `shifted`. */
    private fun shifted(hue: Float, saturation: Float, lightness: (Float) -> Float): Color {
        val hsl = FloatArray(3)
        ColorUtils.colorToHSL(accentArgb(), hsl)
        hsl[0] = ((hsl[0] + hue * 360f) % 360f + 360f) % 360f
        hsl[1] = (hsl[1] + saturation).coerceIn(0f, 1f)
        hsl[2] = lightness(hsl[2]).coerceIn(0f, 1f)
        return Color(ColorUtils.HSLToColor(hsl))
    }

    val accent: Color get() = Color(accentArgb())
    val accentEnd: Color get() = shifted(0.07f, 0f) { it }
    val accentText: Color get() = shifted(0f, 0f) { maxOf(it, 0.8f) }

    /** The base of the clouds, from the top left: the accent, greyed and dark. */
    val glow: Color get() = shifted(0f, -0.4f) { 0.12f }

    /** A darker accent for filled areas (containers). */
    val container: Color get() = shifted(0f, -0.25f) { 0.2f }

    /**
     * The clouds of a backdrop: (centre as a fraction of the screen, radius as a fraction of
     * the longer side, colour, strength at the centre). The desktop's `Backdrop::clouds`, with its
     * radii in pixels over a window about 1100 pixels wide.
     */
    fun clouds(backdrop: String): List<Cloud> {
        fun c(x: Float, y: Float, radius: Float, color: Color, strength: Float) = Cloud(x, y, radius / 1100f, color, strength)
        fun hex(rgb: Int) = Color((0xFF shl 24) or rgb)
        return when (backdrop) {
            "ocean" -> listOf(
                c(0.2f, 0f, 520f, hex(0x2563eb), 0.40f), c(0.75f, 0.3f, 440f, hex(0x06b6d4), 0.24f),
                c(0.98f, 1f, 560f, hex(0x14b8a6), 0.22f), c(0f, 0.9f, 420f, hex(0x3b82f6), 0.22f),
            )
            "sunset" -> listOf(
                c(0.2f, 0f, 520f, hex(0xf97316), 0.30f), c(0.75f, 0.25f, 440f, hex(0xec4899), 0.28f),
                c(0.98f, 1f, 560f, hex(0xa855f7), 0.26f), c(0f, 0.9f, 420f, hex(0xf43f5e), 0.18f),
            )
            "forest" -> listOf(
                c(0.2f, 0f, 520f, hex(0x10b981), 0.32f), c(0.75f, 0.3f, 440f, hex(0x84cc16), 0.16f),
                c(0.98f, 1f, 560f, hex(0x0ea5e9), 0.20f), c(0f, 0.9f, 420f, hex(0x22c55e), 0.18f),
            )
            "plain" -> emptyList()
            // The default: the accent and its violet end only, as the app icon has them.
            "violet" -> listOf(
                c(0.2f, 0f, 540f, accent, 0.40f), c(0.85f, 0.12f, 460f, accentEnd, 0.30f),
                c(0.95f, 1f, 520f, shifted(0.04f, 0f) { it * 0.8f }, 0.16f), c(0f, 0.92f, 420f, shifted(-0.06f, 0f) { it * 0.85f }, 0.20f),
            )
            else -> listOf(
                c(0.22f, 0f, 520f, accent, 0.42f), c(0.72f, 0.28f, 420f, accentEnd, 0.22f),
                c(0.98f, 1f, 560f, hex(0x22c6e8), 0.18f), c(0f, 0.9f, 420f, shifted(-0.08f, 0f) { it }, 0.22f),
            )
        }
    }

    data class Cloud(val x: Float, val y: Float, val radius: Float, val color: Color, val strength: Float)

    // ---- Pictures ----

    sealed interface Wallpaper {
        data class Clouds(val backdrop: String) : Wallpaper
        data class Photo(val id: String) : Wallpaper
        data class Custom(val name: String) : Wallpaper
    }

    /** "aurora", "photo:nebula", "custom:background-…jpg", as the desktop keeps it. */
    fun wallpaperOf(id: String): Wallpaper {
        id.removePrefix("photo:").takeIf { id.startsWith("photo:") && it in PHOTOS }?.let { return Wallpaper.Photo(it) }
        id.removePrefix("custom:").takeIf { id.startsWith("custom:") && plainName(it) }?.let { return Wallpaper.Custom(it) }
        return Wallpaper.Clouds(id.takeIf { it in BACKDROPS } ?: "violet")
    }

    val wallpaper: Wallpaper get() = wallpaperOf(choice.wallpaper)

    /** A file name with no folder in it, so a setting from elsewhere can't point outside. */
    private fun plainName(name: String) =
        name.isNotEmpty() && name != "." && name != ".." && name.none { it == '/' || it == '\\' || it == ':' }

    private fun folder() = File(app.filesDir, "backgrounds").apply { mkdirs() }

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

    fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    /** The custom picture's SHA-256, if the look shows one and it is here. */
    fun pictureSha(): String? {
        val custom = wallpaper as? Wallpaper.Custom ?: return null
        val file = pictureFile(custom.name)?.takeIf { it.isFile } ?: return null
        return sha256(file.readBytes())
    }

    /** The picture to draw, scaled down to about [maxSide] pixels. */
    fun loadBitmap(wallpaper: Wallpaper, maxSide: Int): Bitmap? = try {
        val bytes = when (wallpaper) {
            is Wallpaper.Photo -> app.assets.open("backgrounds/${wallpaper.id}.jpg").use { it.readBytes() }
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

    private fun extensionOf(bytes: ByteArray): String? {
        fun starts(vararg magic: Int) = bytes.size >= magic.size && magic.indices.all { bytes[it].toInt() and 0xFF == magic[it] }
        return when {
            starts(0x89, 0x50, 0x4E, 0x47) -> "png"
            starts(0xFF, 0xD8, 0xFF) -> "jpg"
            starts(0x52, 0x49, 0x46, 0x46) && bytes.size > 12 && String(bytes, 8, 4) == "WEBP" -> "webp"
            starts(0x42, 0x4D) -> "bmp"
            starts(0x47, 0x49, 0x46, 0x38) -> "gif"
            else -> null
        }
    }

    // ---- Sync ----

    /** The look as the Drive file carries it. */
    fun toJson(): ByteArray = JSONObject()
        .put("accent", choice.accent)
        .put("wallpaper", choice.wallpaper)
        .put("changed_at", choice.changedAt)
        .put("picture_sha256", pictureSha() ?: JSONObject.NULL)
        .put("picture_blur", choice.blur)
        .put("picture_dim", choice.dim)
        .toString().toByteArray()

    /** [blur] and [dim] are null in files from before they synced: this device keeps its own. */
    data class Remote(
        val accent: String,
        val wallpaper: String,
        val changedAt: Long,
        val pictureSha: String?,
        val blur: Int? = null,
        val dim: Int? = null,
    )

    fun parse(bytes: ByteArray): Remote? = try {
        val json = JSONObject(String(bytes))
        Remote(
            json.getString("accent"),
            json.getString("wallpaper"),
            json.getLong("changed_at"),
            json.optString("picture_sha256").takeIf { !json.isNull("picture_sha256") && it.isNotEmpty() },
            json.optInt("picture_blur", -1).takeIf { it >= 0 }?.coerceAtMost(100),
            json.optInt("picture_dim", -1).takeIf { it >= 0 }?.coerceAtMost(100),
        )
    } catch (_: Exception) {
        null
    }

    fun toRemoteJson(remote: Remote): ByteArray = JSONObject()
        .put("accent", remote.accent)
        .put("wallpaper", remote.wallpaper)
        .put("changed_at", remote.changedAt)
        .put("picture_sha256", remote.pictureSha ?: JSONObject.NULL)
        .apply {
            remote.blur?.let { put("picture_blur", it) }
            remote.dim?.let { put("picture_dim", it) }
        }
        .toString().toByteArray()

    /** Takes another device's newer look (its picture already saved, if it has one). */
    fun adopt(remote: Remote) {
        store(Choice(remote.accent, remote.wallpaper, remote.changedAt, remote.blur ?: choice.blur, remote.dim ?: choice.dim))
    }

    /** Whether the picture [remote] names is already here with the same bytes. */
    fun hasPicture(remote: Remote): Boolean {
        val custom = wallpaperOf(remote.wallpaper) as? Wallpaper.Custom ?: return true
        val file = pictureFile(custom.name)?.takeIf { it.isFile } ?: return false
        return remote.pictureSha == null || sha256(file.readBytes()) == remote.pictureSha
    }
}
