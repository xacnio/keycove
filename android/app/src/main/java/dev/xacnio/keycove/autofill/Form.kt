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

/**
 * A sign-in form as the autofill framework shows it: where to put the username, the password
 * and a one-time code, and whose form it is (the web page's domain, or the app's package).
 */
class Form(
    val packageName: String,
    val webDomain: String?,
    val usernameIds: List<AutofillId>,
    val passwordIds: List<AutofillId>,
    /** What the person typed, for saving. */
    val username: String?,
    val password: String?,
    /** Fields for a one-time (two-factor) code. */
    val codeIds: List<AutofillId> = emptyList(),
    /** The page's scheme (`https`), when the framework gives it (Android 9 and later). */
    val webScheme: String? = null,
    /** The page of the frame holding the fields, when it is not the top page (a sign-in frame). */
    val framePage: String? = null,
) {
    /** The page as the library matches it: `scheme://host` when the scheme is known, so an http page isn't offered https logins. */
    val site: String? get() = pageOf(webScheme, webDomain)

    /** The top page and the frame the fields are in, which the library ranks together (`find_logins_on`). */
    val pages: List<String> get() = listOfNotNull(site, framePage).distinct()

    val allIds: List<AutofillId> get() = usernameIds + passwordIds + codeIds
    val isEmpty: Boolean get() = usernameIds.isEmpty() && passwordIds.isEmpty() && codeIds.isEmpty()

    /** Only a one-time code to fill (the second step of a sign-in): offer codes, not logins. */
    val isCodeOnly: Boolean get() = codeIds.isNotEmpty() && usernameIds.isEmpty() && passwordIds.isEmpty()

    /** This form with [name] as what was typed for the username (taken from an earlier screen). */
    fun withUsername(name: String): Form =
        Form(packageName, webDomain, usernameIds, passwordIds, name, password, codeIds, webScheme, framePage)

    /**
     * Only a username to type, no password (the first screen of a two-step sign-in): its screen
     * is held for the password screen's save (`SaveInfo.FLAG_DELAY_SAVE`).
     */
    val isUsernameOnly: Boolean get() = usernameIds.isNotEmpty() && passwordIds.isEmpty() && codeIds.isEmpty()

    /** The same sign-in as [other]: the same site (registrable domain) on the web, else the same app. */
    fun sameSignIn(other: Form): Boolean {
        val here = webDomain
        val there = other.webDomain
        if (here == null || there == null) return here == null && there == null && packageName == other.packageName
        return siteOf(here) == siteOf(there)
    }

    companion object {
        /**
         * The form on the screen now: the latest of a request's fill contexts. The earlier ones are
         * screens before it (the same session, or one held with `FLAG_DELAY_SAVE` in another
         * activity, whose field ids mean other views): only [earlierUsername] reads them.
         */
        fun parse(structures: List<AssistStructure>): Form = merged(listOfNotNull(structures.lastOrNull()))

        /** Every context read as one form (what a save read before contexts were told apart). */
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

        /**
         * The username typed on an earlier screen of the same sign-in as [current] (a two-step
         * sign-in: username, then password), the latest first; null when none.
         */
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

private class Field(val id: AutofillId, val kind: Kind, val value: String?, val frame: String? = null)

private class Walker {
    var packageName = ""
    private var webDomain: String? = null
    private var webScheme: String? = null
    private val fields = mutableListOf<Field>()

    /** [frame]: the page of the nearest web node above (the frame the node is in). */
    fun visit(node: AssistStructure.ViewNode, frame: String? = null) {
        var here = frame
        node.webDomain?.takeIf { it.isNotBlank() }?.let { domain ->
            val scheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) node.webScheme?.takeIf(String::isNotBlank) else null
            if (webDomain == null) {
                webDomain = domain
                webScheme = scheme
            }
            here = pageOf(scheme, domain)
        }
        val id = node.autofillId
        if (id != null && node.autofillType == View.AUTOFILL_TYPE_TEXT && node.visibility == View.VISIBLE && node.isEnabled) {
            kindOf(node)?.let { kind ->
                val value = node.autofillValue?.takeIf { it.isText }?.textValue?.toString()
                fields += Field(id, kind, value, here)
            }
        }
        for (index in 0 until node.childCount) visit(node.getChildAt(index), here)
    }

    fun form(): Form {
        val passwords = fields.filter { it.kind == Kind.Password }
        var usernames = fields.filter { it.kind == Kind.Username }
        if (usernames.isEmpty() && passwords.isNotEmpty()) {
            // The text field right before the password: "Phone, email or username".
            val first = fields.indexOf(passwords.first())
            fields.subList(0, first).lastOrNull { it.kind == Kind.Text }?.let { usernames = listOf(it) }
        }
        return Form(
            packageName = packageName,
            webDomain = webDomain,
            usernameIds = usernames.map { it.id }.distinct(),
            passwordIds = passwords.map { it.id }.distinct(),
            username = usernames.firstNotNullOfOrNull { it.value?.takeIf(String::isNotBlank) },
            password = passwords.firstNotNullOfOrNull { it.value?.takeIf(String::isNotEmpty) },
            codeIds = fields.filter { it.kind == Kind.Code }.map { it.id }.distinct(),
            webScheme = webScheme,
            // The frame of the field filled first (password, else username, else code).
            framePage = (passwords + usernames + fields.filter { it.kind == Kind.Code }).firstNotNullOfOrNull { it.frame },
        )
    }

    private fun kindOf(node: AssistStructure.ViewNode): Kind? {
        // The app's own hints first, read as the library reads them (smsOTPCode, password, emailAddress…).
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
            // Not a field that takes text (or the app did not say): only by what it is called.
            if (inputType != InputType.TYPE_NULL || node.className?.contains("EditText") != true) return null
        }
        val described = listOfNotNull(node.idEntry, node.hint, node.contentDescription?.toString()).joinToString(" ").lowercase(Locale.ROOT)
        return textKind(described)
    }

    /** A field by what it is called (name, id, hint, label): the library's word lists. */
    private fun textKind(described: String): Kind = when (formFieldKind(described)) {
        "code" -> Kind.Code
        "password" -> Kind.Password
        "username" -> Kind.Username
        else -> Kind.Text
    }
}

/**
 * The page the library matches logins on, from what an address bar or label shows
 * (`page_from_address`): `scheme://host` when the text starts with a scheme, else the bare host;
 * null when it names no site (blank, spaces, no dot, too short). "m.example.com/login" →
 * "m.example.com".
 */
fun pageOf(text: String): String? = runCatching { pageFromAddress(text) }.getOrNull()

/**
 * The page of a host the framework gave (with its scheme when known). A host it already read
 * stays even without a dot (an intranet name).
 */
fun pageOf(scheme: String?, host: String?): String? {
    if (host.isNullOrBlank()) return null
    val address = scheme?.takeIf { it.isNotBlank() }?.let { "$it://$host" } ?: host
    return pageOf(address) ?: host.trim().lowercase(Locale.ROOT)
}

/** A page as the person reads it: its host (`example.com`). */
fun placeOf(page: String): String = runCatching { hostOf(page) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: page

fun isOlderThanR() = Build.VERSION.SDK_INT < Build.VERSION_CODES.R
