// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.service.autofill.FillEventHistory
import dev.xacnio.keycove.LoginAppIcons
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.accessibility.Browsers
import java.util.concurrent.Executors
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.linkApp

/** "Link on pick": a login filled into an app remembers it, so it next matches by link. */
object AppLinking {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-app-linking").apply { isDaemon = true } }
    private val main = Handler(Looper.getMainLooper())

    /** Dataset ids [fromHistory] already handled in this process. */
    private val handled = LinkedHashSet<String>()

    private const val PREFIX = "keycove.link"

    /** History can be read long after; older datasets no longer link. */
    private const val FRESH_MS = 10 * 60_000L

    /** Links only into apps: no page, not a browser, not Keycove, vault open. */
    fun remember(context: Context, itemId: String, packageName: String?, page: String?) {
        val app = context.applicationContext
        val target = packageName?.trim()?.takeIf { linkable(app, it, page) } ?: return
        if (itemId.isBlank() || !isUnlocked()) return
        worker.execute {
            if (!isUnlocked()) return@execute
            val name = appLabel(app, target).takeIf { it != target }.orEmpty()
            val added = runCatching { linkApp(itemId, "android", target, name) }.getOrDefault(false)
            if (!added) return@execute
            // App icon for the login, as when saved there.
            LoginAppIcons.saved(app, target)
            // Reload, which also schedules a sync.
            main.post { if (isUnlocked()) Session.reload() }
        }
    }

    fun linkable(context: Context, packageName: String, page: String?): Boolean =
        page.isNullOrBlank() && packageName.isNotBlank() && packageName != context.packageName && !isBrowser(context, packageName)

    /** One the floating button reads, or one Credential Manager trusts for sites. */
    private fun isBrowser(context: Context, packageName: String): Boolean =
        Browsers.isBrowser(packageName) || packageName in privilegedBrowsers(context)

    @Volatile
    private var privileged: Set<String>? = null

    /** Google's privileged browser list, bundled for Credential Manager. */
    private fun privilegedBrowsers(context: Context): Set<String> = privileged ?: runCatching {
        val json = context.resources.openRawResource(R.raw.privileged_browsers).bufferedReader().use { it.readText() }
        val apps = org.json.JSONObject(json).getJSONArray("apps")
        (0 until apps.length()).mapNotNull { index ->
            apps.optJSONObject(index)?.optJSONObject("info")?.optString("package_name")?.takeIf { it.isNotBlank() }
        }.toSet()
    }.getOrDefault(emptySet()).also { privileged = it }

    /** Encodes time, login and app so [fromHistory] can link it; null where nothing would be linked. */
    fun datasetId(context: Context, form: Form, item: Item): String? {
        if (item.kind != "login" || !linkable(context, form.packageName, form.pages.firstOrNull())) return null
        return listOf(PREFIX, System.currentTimeMillis().toString(), item.id, form.packageName).joinToString("|")
    }

    /**
     * Datasets fill without Keycove running, so picks are read from
     * [android.service.autofill.AutofillService.getFillEventHistory]. Idempotent; while locked it waits.
     */
    fun fromHistory(context: Context, history: FillEventHistory?) {
        val events = history?.events ?: return
        if (!isUnlocked()) return
        val now = System.currentTimeMillis()
        for (event in events) {
            if (event.type != FillEventHistory.Event.TYPE_DATASET_SELECTED &&
                event.type != FillEventHistory.Event.TYPE_DATASET_AUTHENTICATION_SELECTED
            ) {
                continue
            }
            val id = event.datasetId ?: continue
            val parts = id.split("|")
            if (parts.size != 4 || parts[0] != PREFIX) continue
            synchronized(handled) {
                if (!handled.add(id)) return@synchronized null
                if (handled.size > 200) handled.remove(handled.first())
                id
            } ?: continue
            val madeAt = parts[1].toLongOrNull() ?: continue
            if (now - madeAt !in 0..FRESH_MS) continue
            remember(context, parts[2], parts[3], null)
        }
    }
}
