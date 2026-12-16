package dev.xacnio.keycove.accessibility

/**
 * Browsers and the view id of their address bar, to tell which site a form belongs to. The
 * address bar shows the host (sometimes with a path), which is all matching needs.
 */
object Browsers {
    private val CHROMIUM = listOf("url_bar")
    private val FIREFOX = listOf("mozac_browser_toolbar_url_view", "url_bar_title", "display_url")

    val urlBars: Map<String, List<String>> = mapOf(
        "com.android.chrome" to CHROMIUM,
        "com.chrome.beta" to CHROMIUM,
        "com.chrome.dev" to CHROMIUM,
        "com.chrome.canary" to CHROMIUM,
        "org.chromium.chrome" to CHROMIUM,
        "com.brave.browser" to CHROMIUM,
        "com.brave.browser_beta" to CHROMIUM,
        "com.microsoft.emmx" to CHROMIUM,
        "com.vivaldi.browser" to CHROMIUM,
        "com.kiwibrowser.browser" to CHROMIUM,
        "com.sec.android.app.sbrowser" to listOf("location_bar_edit_text"),
        "com.sec.android.app.sbrowser.beta" to listOf("location_bar_edit_text"),
        "org.mozilla.firefox" to FIREFOX,
        "org.mozilla.firefox_beta" to FIREFOX,
        "org.mozilla.fenix" to FIREFOX,
        "org.mozilla.focus" to FIREFOX,
        "org.mozilla.klar" to FIREFOX,
        "com.opera.browser" to listOf("url_field"),
        "com.opera.browser.beta" to listOf("url_field"),
        "com.opera.mini.native" to listOf("url_field"),
        "com.opera.gx" to listOf("url_field"),
        "com.duckduckgo.mobile.android" to listOf("omnibarTextInput"),
        "com.yandex.browser" to listOf("bro_omnibar_address_title_text"),
        "com.ecosia.android" to CHROMIUM,
        "com.cloudmosa.puffinFree" to listOf("addressbar_url"),
    )

    fun isBrowser(packageName: String) = packageName in urlBars
}
