// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.app.assist.AssistStructure
import android.os.Build
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId
import java.util.Locale
import uniffi.keycove_mobile.autofillHintKind
import uniffi.keycove_mobile.formFieldKind
import uniffi.keycove_mobile.hostOf
import uniffi.keycove_mobile.pageFromAddress
import uniffi.keycove_mobile.siteDomain

class Form(
    val packageName: String,
    /** Of the page or frame the fields are in, as the app says it ([TrustedBrowsers]). */
    val webDomain: String?,
    val usernameIds: List<AutofillId>,
    val passwordIds: List<AutofillId>,
    /** Typed value, for saving. */
    val username: String?,
    val password: String?,
    val codeIds: List<AutofillId> = emptyList(),
    /** Android 9+. */
    val webScheme: String? = null,
) {
    /** `scheme://host` when known, so an http page isn't offered https logins. */
    val site: String? get() = pageOf(webScheme, webDomain)

    val pages: List<String> get() = listOfNotNull(site)

    val allIds: List<AutofillId> get() = usernameIds + passwordIds + codeIds
    val isEmpty: Boolean get() = usernameIds.isEmpty() && passwordIds.isEmpty() && codeIds.isEmpty()

    /** Second step of a sign-in: offer codes, not logins. */
    val isCodeOnly: Boolean get() = codeIds.isNotEmpty() && usernameIds.isEmpty() && passwordIds.isEmpty()

    fun withUsername(name: String): Form =
        Form(packageName, webDomain, usernameIds, passwordIds, name, password, codeIds, webScheme)

    /** First screen of a two-step sign-in; held for the password screen's save (`FLAG_DELAY_SAVE`). */
    val isUsernameOnly: Boolean get() = usernameIds.isNotEmpty() && passwordIds.isEmpty() && codeIds.isEmpty()

    /** Same registrable domain on the web, else the same app. */
    fun sameSignIn(other: Form): Boolean {
        val here = webDomain
        val there = other.webDomain
        if (here == null || there == null) return here == null && there == null && packageName == other.packageName
        return siteOf(here) == siteOf(there)
    }

    companion object {
        /**
         * Only the latest fill context. Earlier ones are previous screens whose field ids may belong to
         * other activities; only [earlierUsername] reads them.
         */
        fun parse(structures: List<AssistStructure>): Form = merged(listOfNotNull(structures.lastOrNull()))

        /** Every context read as one form. */
        fun merged(structures: List<AssistStructure>): Form {
            val walker = Walker()
            structures.forEach { structure ->
                walker.packageName = structure.activityComponent.packageName
                for (index in 0 until structure.windowNodeCount) {
                    walker.visit(structure.getWindowNodeAt(index).rootViewNode)
                }
            }
            return walker.form()
        }

        /** Latest first; null when none. */
        fun earlierUsername(structures: List<AssistStructure>, current: Form): String? =
            structures.dropLast(1).asReversed().asSequence()
                .map { merged(listOf(it)) }
                .firstOrNull { !it.username.isNullOrBlank() && it.sameSignIn(current) }
                ?.username

        private fun siteOf(host: String): String =
            runCatching { siteDomain(host) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: host.trim().lowercase(Locale.ROOT)
    }
}

private enum class Kind { Username, Password, Code, Text }

/** A web document: the page, or a frame in it. */
private class Page(val domain: String, val scheme: String?) {
    val address = pageOf(scheme, domain)
}

private class Field(val id: AutofillId, val kind: Kind, val value: String?, val focused: Boolean, val page: Page?)

private class Walker {
    var packageName = ""
    private val found = mutableListOf<Field>()

    /** [page]: of the nearest web node above. */
    fun visit(node: AssistStructure.ViewNode, page: Page? = null) {
        var here = page
        node.webDomain?.takeIf { it.isNotBlank() }?.let { domain ->
            val scheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) node.webScheme?.takeIf(String::isNotBlank) else null
            here = Page(domain, scheme)
        }
        val id = node.autofillId
        if (id != null && node.autofillType == View.AUTOFILL_TYPE_TEXT && node.visibility == View.VISIBLE && node.isEnabled) {
            kindOf(node)?.let { kind ->
                val value = node.autofillValue?.takeIf { it.isText }?.textValue?.toString()
                found += Field(id, kind, value, node.isFocused, here)
            }
        }
        for (index in 0 until node.childCount) visit(node.getChildAt(index), here)
    }

    /**
     * Only the fields of one page: a login belongs to one site, and a frame of another may sit right
     * beside its form. The page of the focused field, else of the first password.
     */
    fun form(): Form {
        val main = found.firstOrNull { it.focused } ?: found.firstOrNull { it.kind == Kind.Password } ?: found.firstOrNull()
        val page = main?.page
        val fields = found.filter { it.page?.address == page?.address }
        val passwords = fields.filter { it.kind == Kind.Password }
        var usernames = fields.filter { it.kind == Kind.Username }
        if (usernames.isEmpty() && passwords.isNotEmpty()) {
            // The field right before the password: "Phone, email or username".
            val first = fields.indexOf(passwords.first())
            fields.subList(0, first).lastOrNull { it.kind == Kind.Text }?.let { usernames = listOf(it) }
        }
        return Form(
            packageName = packageName,
            webDomain = page?.domain,
            usernameIds = usernames.map { it.id }.distinct(),
            passwordIds = passwords.map { it.id }.distinct(),
            username = usernames.firstNotNullOfOrNull { it.value?.takeIf(String::isNotBlank) },
            password = passwords.firstNotNullOfOrNull { it.value?.takeIf(String::isNotEmpty) },
            codeIds = fields.filter { it.kind == Kind.Code }.map { it.id }.distinct(),
            webScheme = page?.scheme,
        )
    }

    private fun kindOf(node: AssistStructure.ViewNode): Kind? {
        // App-provided hints first (smsOTPCode, password, emailAddress…).
        node.autofillHints?.forEach { hint ->
            when (autofillHintKind(hint)) {
                "code" -> return Kind.Code
                "password" -> return Kind.Password
                "username" -> return Kind.Username
                "other" -> return null
            }
        }
        node.htmlInfo?.let { html ->
            if (!html.tag.equals("input", ignoreCase = true)) return null
            val attributes = html.attributes.orEmpty().associate { it.first.lowercase(Locale.ROOT) to it.second.orEmpty().lowercase(Locale.ROOT) }
            val type = attributes["type"].orEmpty()
            if (attributes["autocomplete"].orEmpty().split(' ').contains("one-time-code")) return Kind.Code
            if (type == "password") return Kind.Password
            if (type in setOf("hidden", "submit", "button", "checkbox", "radio", "search", "file", "image", "reset")) return null
            if (type == "email") return Kind.Username
            val described = listOf("name", "id", "autocomplete", "placeholder", "aria-label").joinToString(" ") { attributes[it].orEmpty() }
            return textKind(described)
        }
        val inputType = node.inputType
        val klass = inputType and InputType.TYPE_MASK_CLASS
        val variation = inputType and InputType.TYPE_MASK_VARIATION
        if (klass == InputType.TYPE_CLASS_TEXT) {
            when (variation) {
                InputType.TYPE_TEXT_VARIATION_PASSWORD,
                InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
                InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD -> return Kind.Password
                InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
                InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> return Kind.Username
            }
        }
        if (klass == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD) return Kind.Password
        if (klass != InputType.TYPE_CLASS_TEXT && klass != InputType.TYPE_CLASS_NUMBER && klass != InputType.TYPE_CLASS_PHONE) {
            // Not a text field (or undeclared): match by name only.
            if (inputType != InputType.TYPE_NULL || node.className?.contains("EditText") != true) return null
        }
        val described = listOfNotNull(node.idEntry, node.hint, node.contentDescription?.toString()).joinToString(" ").lowercase(Locale.ROOT)
        return textKind(described)
    }

    /** The library's word lists over name, id, hint and label. */
    private fun textKind(described: String): Kind = when (formFieldKind(described)) {
        "code" -> Kind.Code
        "password" -> Kind.Password
        "username" -> Kind.Username
        else -> Kind.Text
    }
}

/** `page_from_address`: `scheme://host` if a scheme is shown, else bare host; null if no site. */
fun pageOf(text: String): String? = runCatching { pageFromAddress(text) }.getOrNull()

/** A framework-given host stays even without a dot (intranet names). */
fun pageOf(scheme: String?, host: String?): String? {
    if (host.isNullOrBlank()) return null
    val address = scheme?.takeIf { it.isNotBlank() }?.let { "$it://$host" } ?: host
    return pageOf(address) ?: host.trim().lowercase(Locale.ROOT)
}

fun placeOf(page: String): String = runCatching { hostOf(page) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: page

fun isOlderThanR() = Build.VERSION.SDK_INT < Build.VERSION_CODES.R
