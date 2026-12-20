package dev.xacnio.keycove

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Handler
import android.os.Looper
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import uniffi.keycove_mobile.appsMissingIcons
import uniffi.keycove_mobile.giveAppIcon
import uniffi.keycove_mobile.isUnlocked

/**
 * Logins used only in an app (saved from autofill or the accessibility service: an app link, no
 * address) take the app's own icon, as logins of a site take the site's. The icon comes from the
 * phone (the package manager), drawn once per app while the process lives; nothing goes online.
 * Only apps this phone can see are handled: the one just signed into, and those the manifest's
 * launcher query shows (no QUERY_ALL_PACKAGES).
 */
object LoginAppIcons {
    /** Side of the icon handed to the library, which shrinks it like a site icon. */
    private const val SIDE = 96

    /** The drawn icon per package this session; null when the phone has none to give. */
    private val drawn = HashMap<String, ByteArray?>()
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-app-icons").apply { isDaemon = true } }
    private val main = Handler(Looper.getMainLooper())

    /** A login was just saved for app [packageName]: its icon, even if the phone hid it earlier. */
    fun saved(context: Context, packageName: String?) {
        val app = context.applicationContext
        val name = packageName?.takeIf { it.isNotBlank() } ?: return
        worker.execute {
            drawn.remove(name)
            run(app)
        }
    }

    /** After unlocking or a change: the icons of installed apps whose logins have none. */
    fun soon(context: Context) {
        val app = context.applicationContext
        worker.execute { run(app) }
    }

    /** On the worker thread: gives every app that waits its icon; the list is read again after. */
    private fun run(context: Context) {
        if (!isUnlocked()) return
        val waiting = try {
            appsMissingIcons().filter { it.platform == "android" }.map { it.appId }.distinct()
        } catch (_: Exception) {
            return
        }
        var given = 0u
        for (packageName in waiting) {
            val png = if (drawn.containsKey(packageName)) drawn[packageName] else draw(context, packageName).also { drawn[packageName] = it }
            if (png == null) continue
            given += try {
                giveAppIcon("android", packageName, png)
            } catch (_: Exception) {
                0u
            }
        }
        // The list again, which also syncs the change soon.
        if (given > 0u) main.post { if (isUnlocked()) Session.reload() }
    }

    /** The app's icon as a [SIDE] px PNG (adaptive icons drawn in the phone's shape); null when not visible or iconless. */
    private fun draw(context: Context, packageName: String): ByteArray? = try {
        val packages = context.packageManager
        // An app without an icon of its own would get the system's generic one.
        if (packages.getApplicationInfo(packageName, 0).icon == 0) {
            null
        } else {
            val icon = packages.getApplicationIcon(packageName).mutate()
            val bitmap = Bitmap.createBitmap(SIDE, SIDE, Bitmap.Config.ARGB_8888)
            icon.setBounds(0, 0, SIDE, SIDE)
            icon.draw(Canvas(bitmap))
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            bitmap.recycle()
            out.toByteArray()
        }
    } catch (_: Exception) {
        // Not installed, or hidden from Keycove by package visibility.
        null
    }
}
