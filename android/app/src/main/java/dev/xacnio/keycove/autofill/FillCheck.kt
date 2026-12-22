// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.content.Context
import dev.xacnio.keycove.Profiles
import uniffi.keycove_mobile.FillDoubt
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.fillDoubt
import uniffi.keycove_mobile.siteDomain

/**
 * What to ask before a login goes where Keycove only guesses it belongs. The answer names the real
 * app, its package and the whole site, and is asked once per login and place.
 */
object FillCheck {
    enum class Why {
        /** The login isn't linked to this app; its name or package only looks like it. */
        App,
        /** An app that isn't a known browser says it shows this site. */
        Claim,
        /** A web page in an app, its address unreadable. */
        WebPage,
        /** The fields are on another page, embedded in the one shown. */
        Frame,
        /** A 2FA code without an address, titled as the site. */
        Code,
        /** The address bar hides whether the page is https. */
        Scheme,
    }

    class Question(val why: Why, val appName: String, val packageName: String, val site: String?, internal val key: String?)

    /** Null when nothing needs asking, or it was answered before. */
    fun question(
        context: Context,
        item: Item,
        packageName: String,
        page: String?,
        codes: Boolean = false,
        webPage: Boolean = false,
        nested: Boolean = false,
    ): Question? {
        val pages = listOfNotNull(page?.takeIf { it.isNotBlank() })
        val claimed = pages.isNotEmpty() && !TrustedBrowsers.isTrusted(context, packageName)
        val why = when {
            // Not remembered: the next page in there may be anyone's.
            pages.isEmpty() && webPage -> Why.WebPage
            nested -> Why.Frame
            claimed -> Why.Claim
            else -> when (runCatching { fillDoubt(item.id, pages, packageName, TrustedBrowsers.signer(context, packageName), codes) }.getOrDefault(FillDoubt.APP_NAME)) {
                FillDoubt.APP_NAME -> Why.App
                FillDoubt.SITE_NAME -> Why.Code
                FillDoubt.SCHEME -> Why.Scheme
                null -> return null
            }
        }
        val site = page?.let(::placeOf)
        val key = when (why) {
            Why.WebPage, Why.Frame -> null
            else -> listOf(why.name, item.id, packageName, TrustedBrowsers.signer(context, packageName), siteOf(page)).joinToString("|")
        }
        if (key != null && Approved.has(key)) return null
        return Question(why, appLabel(context, packageName), packageName, site, key)
    }

    /** The user agreed. An app gets linked and a code bound to its site by the fill itself. */
    fun agreed(question: Question) {
        question.key?.let(Approved::add)
    }

    private fun siteOf(page: String?): String {
        val host = page?.let(::placeOf) ?: return ""
        return runCatching { siteDomain(host) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: host
    }

    /** Answers, as HMACs like [LoginHints]: a copy of the prefs doesn't tell which sites were used. */
    private object Approved {
        private const val ANSWERS = "fill_places_approved"
        private const val MAX = 500

        private fun read(): List<String> = Profiles.vaultPrefs().getString(ANSWERS, null).orEmpty().split(",").filter { it.isNotEmpty() }

        fun has(key: String): Boolean = LoginHints.digest(key)?.let { it in read() } ?: false

        fun add(key: String) {
            val digest = LoginHints.digest(key) ?: return
            val kept = (read() - digest + digest).takeLast(MAX)
            Profiles.vaultPrefs().edit().putString(ANSWERS, kept.joinToString(",")).apply()
        }

        fun clear() = Profiles.vaultPrefs().edit().remove(ANSWERS).apply()
    }

    fun clear() = Approved.clear()
}
