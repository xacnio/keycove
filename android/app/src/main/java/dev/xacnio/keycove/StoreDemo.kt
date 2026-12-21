// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.LocaleList
import dev.xacnio.keycove.sync.CloudSync
import uniffi.keycove_mobile.createSampleVault
import uniffi.keycove_mobile.isUnlocked
import java.io.File
import java.util.Locale

/**
 * Store screenshots, debug builds only: `keycove-demo://store?lang=en|tr&screen=<id>`, or
 * `keycove-demo://store/<lang>/<id>` (the link's intent filter lives in src/debug). Each link wipes `filesDir/store-demo/<lang>`, fills it with the
 * library's sample vault (`create_sample_vault`) and opens [SCREENS] in that language. The real
 * vault folder, profiles, Keystore and prefs are left alone; sync, site icons, watch, renewals,
 * biometric enrollment and auto-lock stay off until the process ends. scripts/store-screens/android.py
 * drives it.
 */
object StoreDemo {
    const val SCHEME = "keycove-demo"
    private const val HOST = "store"
    private const val PREFS = "keycove-store-demo"

    val SCREENS = listOf("01-vault", "02-item", "03-generator", "04-codes", "05-check", "06-cards", "07-lock")
    private val LANGUAGES = setOf("en", "tr")

    /** True for the rest of the process once a link was opened. Never in release builds. */
    @Volatile
    var active = false
        private set

    private var language: String? = null

    /** The screens to open, consumed by the vault's navigation. */
    private var stack: List<String>? = null

    /** Set by onNewIntent so the recreated activity handles the link again. */
    var restart = false

    fun link(intent: Intent?): Uri? {
        if (!BuildConfig.DEBUG) return null
        val data = intent?.data ?: return null
        return data.takeIf { it.scheme == SCHEME && it.host == HOST }
    }

    /** Before super.onCreate and setContent. */
    fun start(activity: Activity, link: Uri) {
        if (!BuildConfig.DEBUG) return
        // `?lang=tr&screen=02-item`, or `/tr/02-item` where a shell would split the link at `&`.
        val path = link.pathSegments
        val lang = (link.getQueryParameter("lang") ?: path.getOrNull(0))?.lowercase(Locale.ROOT)?.takeIf { it in LANGUAGES } ?: "en"
        val screen = (link.getQueryParameter("screen") ?: path.getOrNull(1))?.takeIf { it in SCREENS } ?: SCREENS.first()
        val app = activity.applicationContext
        active = true
        language = lang
        applyLocale(activity)
        // Leave whatever is open without syncing or locking through Session (no upload, no hooks).
        if (isUnlocked()) uniffi.keycove_mobile.lock()
        val dir = File(app.filesDir, "store-demo/$lang")
        dir.deleteRecursively()
        dir.mkdirs()
        uniffi.keycove_mobile.start(dir.path, lang)
        createSampleVault(lang)
        Session.useStoreDemoPrefs(
            app.getSharedPreferences(PREFS, Context.MODE_PRIVATE).also {
                it.edit().clear()
                    .putBoolean("biometric_unlock_enabled", false)
                    .putBoolean("fetch_site_icons", false)
                    .commit()
            },
        )
        Profiles.enterStoreDemo()
        Look.init(app)
        CloudSync.profileChanged()
        Session.refresh()
        stack = when (screen) {
            "01-vault" -> listOf("home", "list:all")
            "02-item" -> listOf("home", itemRoute("github.com"))
            "03-generator" -> listOf("generator")
            "04-codes" -> listOf("home", "list:otp")
            "05-check" -> listOf("home", "audit:weak")
            "06-cards" -> listOf("home", cardRoute())
            else -> listOf("home")
        }
        if (screen == "07-lock") Session.lock()
    }

    private fun itemRoute(site: String): String {
        val item = Session.itemList.value.firstOrNull { it.site.equals(site, ignoreCase = true) }
            ?: Session.itemList.value.firstOrNull { it.title.equals("GitHub", ignoreCase = true) }
        return item?.let { "detail:${it.id}" } ?: "home"
    }

    /** The most recently used card: the sample puts TROY first in Turkish. */
    private fun cardRoute(): String =
        Session.itemList.value.filter { it.kind == "card" }.maxByOrNull { it.usedAt }?.let { "detail:${it.id}" } ?: "list:kind:card"

    fun takeStack(): List<String>? = stack.also { stack = null }

    /** The app follows the phone's language; the demo forces its own. Before setContent. */
    fun applyLocale(activity: Activity) {
        val lang = language ?: return
        val locale = Locale.forLanguageTag(lang)
        Locale.setDefault(locale)
        for (resources in listOf(activity.resources, activity.applicationContext.resources)) {
            val config = Configuration(resources.configuration)
            config.setLocales(LocaleList(locale))
            @Suppress("DEPRECATION")
            resources.updateConfiguration(config, resources.displayMetrics)
        }
    }
}
