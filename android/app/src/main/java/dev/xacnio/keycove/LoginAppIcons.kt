// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
 * App icons for app-only logins, read from the package manager; nothing goes online.
 * Only apps visible to Keycove (no QUERY_ALL_PACKAGES).
 */
object LoginAppIcons {
    /** Icon side in px; the library scales it like a site icon. */
    private const val SIDE = 96

    /** Per package; null when the phone has none. */
    private val drawn = HashMap<String, ByteArray?>()
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-app-icons").apply { isDaemon = true } }
    private val main = Handler(Looper.getMainLooper())

    /** Retries even if the app was hidden earlier. */
    fun saved(context: Context, packageName: String?) {
        val app = context.applicationContext
        val name = packageName?.takeIf { it.isNotBlank() } ?: return
        worker.execute {
            drawn.remove(name)
            run(app)
        }
    }

    fun soon(context: Context) {
        val app = context.applicationContext
        worker.execute { run(app) }
    }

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
        // Also schedules a sync.
        if (given > 0u) main.post { if (isUnlocked()) Session.reload() }
    }

    /** Adaptive icons are drawn in the phone's shape. Null when not visible or iconless. */
    private fun draw(context: Context, packageName: String): ByteArray? = try {
        val packages = context.packageManager
        // Skip the system's generic icon.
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
        // Not installed, or hidden by package visibility.
        null
    }
}
