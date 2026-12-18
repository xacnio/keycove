package dev.xacnio.keycove.autofill

import android.app.assist.AssistStructure
import android.os.Build
import android.text.InputType
import android.view.View
import android.view.autofill.AutofillId
import java.util.Locale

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
) {
    val allIds: List<AutofillId> get() = usernameIds + passwordIds + codeIds
    val isEmpty: Boolean get() = usernameIds.isEmpty() && passwordIds.isEmpty() && codeIds.isEmpty()

    /** Only a one-time code to fill (the second step of a sign-in): offer codes, not logins. */
    val isCodeOnly: Boolean get() = codeIds.isNotEmpty() && usernameIds.isEmpty() && passwordIds.isEmpty()

    companion object {
        fun parse(structures: List<AssistStructure>): Form {
            val walker = Walker()
            structures.forEach { structure ->
                walker.packageName = structure.activityComponent.packageName
                for (index in 0 until structure.windowNodeCount) {
                    walker.visit(structure.getWindowNodeAt(index).rootViewNode)
                }
            }
            return walker.form()
        }
    }
}

private enum class Kind { Username, Password, Code, Text }

private class Field(val id: AutofillId, val kind: Kind, val value: String?)

private class Walker {
    var packageName = ""
    private var webDomain: String? = null
    private val fields = mutableListOf<Field>()

    fun visit(node: AssistStructure.ViewNode) {
        node.webDomain?.takeIf { it.isNotBlank() && webDomain == null }?.let { webDomain = it }
        val id = node.autofillId
        if (id != null && node.autofillType == View.AUTOFILL_TYPE_TEXT && node.visibility == View.VISIBLE && node.isEnabled) {
            kindOf(node)?.let { kind ->
                val value = node.autofillValue?.takeIf { it.isText }?.textValue?.toString()
                fields += Field(id, kind, value)
            }
        }
        for (index in 0 until node.childCount) visit(node.getChildAt(index))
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
        )
    }

    private fun kindOf(node: AssistStructure.ViewNode): Kind? {
        node.autofillHints?.forEach { hint ->
            val lower = hint.lowercase(Locale.ROOT)
            when {
                // smsOTPCode, 2faAppOTPCode, one-time-code (before "password": "otpPassword" is a code too).
                "otp" in lower || "one-time-code" in lower || "onetimecode" in lower -> return Kind.Code
                "password" in lower -> return Kind.Password
                lower in USERNAME_HINTS || "username" in lower || "email" in lower -> return Kind.Username
                lower in IGNORED_HINTS -> return null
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

    private fun textKind(described: String): Kind = when {
        CODE_WORDS.any { it in described } -> Kind.Code
        PASSWORD_WORDS.any { it in described } && SEARCH_WORDS.none { it in described } -> Kind.Password
        USERNAME_WORDS.any { it in described } -> Kind.Username
        else -> Kind.Text
    }

    companion object {
        val USERNAME_HINTS = setOf("username", "emailaddress", "email", "phone", "phonenumber", "login")
        val IGNORED_HINTS = setOf("creditcardnumber", "creditcardsecuritycode", "postaladdress", "postalcode", "name")
        val PASSWORD_WORDS = listOf("password", "passwd", "pass_", "pwd", "şifre", "sifre", "parola", "passwort", "contraseña", "mot de passe")
        val SEARCH_WORDS = listOf("search", "arama", "query")
        /** A two-factor code field, by its name, id or label. */
        val CODE_WORDS = listOf(
            "otp", "totp", "2fa", "mfa", "one-time", "onetime", "one_time", "authcode", "auth_code", "auth-code",
            "verification_code", "verificationcode", "verification code", "tek kullanımlık", "doğrulama kodu",
            "dogrulama kodu", "dogrulama_kodu",
        )
        val USERNAME_WORDS = listOf("user", "email", "e-mail", "e-posta", "eposta", "login", "account", "kullanıcı", "kullanici", "phone", "telefon", "mail")
    }
}

/** The page's domain from a URL bar text: "m.example.com/login" → "m.example.com". */
fun domainOf(text: String): String? {
    val trimmed = text.trim()
    if (trimmed.isEmpty() || ' ' in trimmed) return null
    // The scheme only when it starts the address: one later on is part of it (a sign-in page's
    // `continue=https://…` would otherwise pass for the site).
    val scheme = trimmed.indexOf("://")
    val separator = trimmed.indexOfFirst { it == '/' || it == '?' || it == '#' }
    val rest = if (scheme >= 0 && (separator < 0 || scheme < separator)) trimmed.substring(scheme + 3) else trimmed
    val host = rest.substringBefore('/').substringBefore('?').substringBefore('#').substringAfterLast('@').substringBefore(':')
    return host.lowercase(Locale.ROOT).takeIf { '.' in it && it.length >= 4 }
}

fun isOlderThanR() = Build.VERSION.SDK_INT < Build.VERSION_CODES.R
