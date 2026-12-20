package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.compose.runtime.remember
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.NewLoginScreen
import dev.xacnio.keycove.ui.OverlayHost
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.AppLinkInput
import uniffi.keycove_mobile.ItemInput
import uniffi.keycove_mobile.newItem

/**
 * The floating tab's "Add login for <site>": the app's login editor for a new login, its title,
 * address (a web page) or app link (an app, as a captured login keeps it) and the username
 * already typed into the form filled in. A locked vault is unlocked first. Once saved, the new
 * login is typed into the form ([KeycoveAccessibilityService.fillWhenBack]); backed out, the
 * form is just shown again.
 */
class AddLoginActivity : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val packageName = intent.getStringExtra(EXTRA_PACKAGE).orEmpty()
        // The page as the library matches logins (`scheme://host` or the bare host); null in an app.
        val page = intent.getStringExtra(EXTRA_PAGE)
        val username = intent.getStringExtra(EXTRA_USERNAME).orEmpty()
        val appName = appLabel(this, packageName)
        val site = page?.let(::siteName)
        setContent {
            KeycoveTheme {
                OverlayHost {
                    UnlockedOr(this, getString(R.string.unlock_to_save, site ?: appName)) {
                        val preset = remember { runCatching { preset(packageName, page, site, appName, username) }.getOrNull() }
                        if (preset == null) {
                            // The library could not start a login (it never should): nothing to show.
                            finish()
                            return@UnlockedOr
                        }
                        NewLoginScreen(preset) { saved ->
                            if (saved != null) {
                                // Saved for an app (no page): it takes the app's icon.
                                if (page == null) dev.xacnio.keycove.LoginAppIcons.saved(this@AddLoginActivity, packageName)
                                KeycoveAccessibilityService.loginAdded()
                                KeycoveAccessibilityService.fillWhenBack(packageName, page, saved)
                            }
                            finish()
                        }
                    }
                }
            }
        }
    }

    /** A new login for the page (its address, named after its site) or else for the app (its link, named after it). */
    private fun preset(packageName: String, page: String?, site: String?, appName: String, username: String): ItemInput {
        val start = newItem("login")
        return if (page != null) {
            val url = if (page.contains("://")) page else "https://$page"
            start.copy(title = site ?: page, urls = listOf(url), username = username)
        } else {
            // As a captured login keeps its app (the library's `capture`): platform, package, its name.
            val apps = if (packageName.isBlank()) emptyList() else listOf(AppLinkInput("android", packageName, "", appName))
            start.copy(title = appName, apps = apps, username = username)
        }
    }

    companion object {
        private const val EXTRA_PACKAGE = "package"
        private const val EXTRA_PAGE = "page"
        private const val EXTRA_USERNAME = "username"

        fun intent(context: Context, packageName: String, page: String?, username: String?): Intent =
            Intent(context, AddLoginActivity::class.java)
                .putExtra(EXTRA_PACKAGE, packageName)
                .putExtra(EXTRA_PAGE, page)
                .putExtra(EXTRA_USERNAME, username)
    }
}

/** A page's site as a login is named after it: its registrable domain (`accounts.google.com` → `google.com`). */
internal fun siteName(page: String): String =
    runCatching { uniffi.keycove_mobile.siteDomain(page) }.getOrNull()?.takeIf { it.isNotBlank() }
        ?: dev.xacnio.keycove.autofill.placeOf(page)
