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

/**
 * "Link on pick": a login the person fills into an app (not a page in a browser) remembers that
 * app, the way a login saved there does ([AddLoginActivity]'s preset: platform `android`, the
 * package, the app's name). Next time it is offered by the link, not by a guess from the
 * package's words. Every way of filling calls [remember]: autofill (through [fromHistory] for
 * the datasets that fill without Keycove running, directly for [AutofillActivity]'s pick), the
 * floating button's list, the Quick Settings sheet and Credential Manager's passwords. Nothing is
 * shown: the link is on the login's page.
 */
object AppLinking {
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "keycove-app-linking").apply { isDaemon = true } }
    private val main = Handler(Looper.getMainLooper())

    /** Dataset ids [fromHistory] already linked (or turned down) in this process. */
    private val handled = LinkedHashSet<String>()

    private const val PREFIX = "keycove.link"

    /** How old a dataset may be for its selection to still link: history can be read long after. */
    private const val FRESH_MS = 10 * 60_000L

    /**
     * Login [itemId] was just filled into [packageName]. Links it when that is an app: no page
     * ([page] null or blank), not a browser, not Keycove; the vault open. The library leaves an
     * item that is not a login, or is already linked, as it is.
     */
    fun remember(context: Context, itemId: String, packageName: String?, page: String?) {
        val app = context.applicationContext
        val target = packageName?.trim()?.takeIf { linkable(app, it, page) } ?: return
        if (itemId.isBlank() || !isUnlocked()) return
        worker.execute {
            if (!isUnlocked()) return@execute
            val name = appLabel(app, target).takeIf { it != target }.orEmpty()
            val added = runCatching { linkApp(itemId, "android", target, name) }.getOrDefault(false)
            if (!added) return@execute
            // The app's icon for the login (when it has no site), as for a login saved there.
            LoginAppIcons.saved(app, target)
            // The lists again, and the change synced soon.
            main.post { if (isUnlocked()) Session.reload() }
        }
    }

    /** Whether a fill into [packageName] (on [page]) is one into an app that a login may be linked to. */
    fun linkable(context: Context, packageName: String, page: String?): Boolean =
        page.isNullOrBlank() && packageName.isNotBlank() && packageName != context.packageName && !isBrowser(context, packageName)

    /** A browser: one the floating button reads the address of, or one Credential Manager trusts for sites. */
    private fun isBrowser(context: Context, packageName: String): Boolean =
        Browsers.isBrowser(packageName) || packageName in privilegedBrowsers(context)

    @Volatile
    private var privileged: Set<String>? = null

    /** The packages of Google's list of privileged browsers (bundled for Credential Manager). */
    private fun privilegedBrowsers(context: Context): Set<String> = privileged ?: runCatching {
        val json = context.resources.openRawResource(R.raw.privileged_browsers).bufferedReader().use { it.readText() }
        val apps = org.json.JSONObject(json).getJSONArray("apps")
        (0 until apps.length()).mapNotNull { index ->
            apps.optJSONObject(index)?.optJSONObject("info")?.optString("package_name")?.takeIf { it.isNotBlank() }
        }.toSet()
    }.getOrDefault(emptySet()).also { privileged = it }

    /**
     * The id for an autofill dataset that fills [item] into [form], so [fromHistory] can link it
     * once the person picks it (the dataset fills without Keycove running): null where nothing
     * would be linked (a page, a browser, not a login). Carries when it was made, the login and
     * the app.
     */
    fun datasetId(context: Context, form: Form, item: Item): String? {
        if (item.kind != "login" || !linkable(context, form.packageName, form.pages.firstOrNull())) return null
        return listOf(PREFIX, System.currentTimeMillis().toString(), item.id, form.packageName).joinToString("|")
    }

    /**
     * Links the logins of the datasets the person picked, by what the system recorded of the last
     * response ([android.service.autofill.AutofillService.getFillEventHistory]). Each once; read
     * again later (the history stays until the next response), it changes nothing. Locked, it
     * waits: the next read after unlocking (while the dataset is fresh) links it.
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
                // Bounded: a few hundred picks at most in a process's life.
                if (handled.size > 200) handled.remove(handled.first())
                id
            } ?: continue
            val madeAt = parts[1].toLongOrNull() ?: continue
            if (now - madeAt !in 0..FRESH_MS) continue
            remember(context, parts[2], parts[3], null)
        }
    }
}
