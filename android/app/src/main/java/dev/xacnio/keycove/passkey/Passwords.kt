package dev.xacnio.keycove.passkey

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.credentials.provider.BeginGetCredentialResponse
import androidx.credentials.provider.BeginGetPasswordOption
import androidx.credentials.provider.CallingAppInfo
import androidx.credentials.provider.PasswordCredentialEntry
import dev.xacnio.keycove.R
import dev.xacnio.keycove.autofill.ExcludedApps
import dev.xacnio.keycove.autofill.LoginHints
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.autofill.pageOf
import dev.xacnio.keycove.autofill.placeOf
import java.time.Instant
import java.util.Locale
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.findLogins

/**
 * The vault's logins as passwords in Android's Credential Manager (Android 14+): an app that
 * signs in through the system's sheet ("Use saved password") gets one entry per login saved for
 * it, and one that saves a password through it can keep it in Keycove ([PasskeyActivity] does
 * both once an entry is picked). The same matching as autofill: the app's package, or the page
 * when the caller is a browser speaking for one.
 */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
object Passwords {
    /**
     * Who is asking: the page a browser speaks for (`scheme://host`), else the app itself.
     * [packageName] is the caller's own package either way (in a browser the library ignores it).
     */
    class Caller(val packageName: String, val page: String?) {
        /** As the person reads it: the page's host, else the app's name. */
        fun place(context: Context): String = page?.let(::placeOf) ?: appLabel(context, packageName)

        val pages: List<String> get() = listOfNotNull(page)
    }

    /**
     * The caller of a request, or null when it can't be trusted with any password. Any app may
     * ask with an origin (the permission for that is an ordinary one), so the origin counts only
     * for the browsers Google's list of privileged apps vouches for, by package and signing
     * certificate (`CallingAppInfo.getOrigin` checks both): another app claiming a site's origin
     * gets nothing, rather than that site's passwords or its own.
     */
    fun caller(context: Context, info: CallingAppInfo?): Caller? {
        info ?: return null
        if (!info.isOriginPopulated()) return Caller(info.packageName, null)
        val origin = runCatching { info.getOrigin(allowlist(context)) }.getOrNull() ?: return null
        val page = pageOf(origin) ?: return null
        return Caller(info.packageName, page)
    }

    @Volatile
    private var allowlist: String? = null

    /** Google's list of privileged browsers (`gstatic.com/gpm-passkeys-privileged-apps/apps.json`), bundled. */
    private fun allowlist(context: Context): String =
        allowlist ?: context.resources.openRawResource(R.raw.privileged_browsers)
            .bufferedReader().use { it.readText() }
            .also { allowlist = it }

    /**
     * Whether a locked vault should offer "Unlock Keycove" for these password options: not for
     * an app excluded from autofill suggestions, nor where the hints kept while locked say the
     * vault has nothing ([LoginHints]; no hints yet: as before, offered).
     */
    fun worthUnlocking(caller: Caller?, options: List<BeginGetPasswordOption>): Boolean {
        if (options.isEmpty() || caller == null) return false
        if (ExcludedApps.isExcluded(caller.packageName, ExcludedApps.Part.Fill)) return false
        return LoginHints.hinted(caller.pages, caller.packageName) != false
    }

    /**
     * The logins for [caller] (the vault is open), only those whose username is among an
     * option's `allowedUserIds` when it names any. Keycove's own fill rules: nothing in an app
     * excluded from autofill suggestions.
     */
    fun logins(caller: Caller, allowed: Set<String> = emptySet()): List<Item> {
        if (ExcludedApps.isExcluded(caller.packageName, ExcludedApps.Part.Fill)) return emptyList()
        val found = runCatching { findLogins(caller.page, caller.packageName) }.getOrDefault(emptyList())
            .filter { it.kind == "login" }
        if (allowed.isEmpty()) return found
        val wanted = allowed.map { it.trim().lowercase(Locale.ROOT) }.toSet()
        return found.filter { it.subtitle.trim().lowercase(Locale.ROOT) in wanted }
    }

    /**
     * One entry per login for every password option among [options], each opening
     * [PasskeyActivity], which reads the password only once it is picked.
     */
    fun addEntries(context: Context, caller: Caller?, options: List<BeginGetPasswordOption>, response: BeginGetCredentialResponse.Builder) {
        caller ?: return
        for (option in options) {
            for (login in logins(caller, option.allowedUserIds)) {
                // The entry's main line must not be empty: a login without a username shows its name.
                val name = login.subtitle.ifBlank { login.title }.ifBlank { context.getString(R.string.app_name) }
                val intent = PasskeyActivity.passwordGet(context, login.id, caller.place(context))
                val entry = PasswordCredentialEntry.Builder(context, name, pending(context, intent), option)
                    .apply {
                        login.title.takeIf { it.isNotBlank() && it != name }?.let { setDisplayName(it) }
                        if (login.usedAt > 0) setLastUsedTime(Instant.ofEpochMilli(login.usedAt))
                    }
                    .build()
                response.addCredentialEntry(entry)
            }
        }
    }

    fun createIntent(context: Context, place: String): PendingIntent = pending(context, PasskeyActivity.passwordCreate(context, place))

    /** Passkeys' request codes: every entry opens [PasskeyActivity], so they must never share one. */
    private fun pending(context: Context, intent: Intent): PendingIntent = Passkeys.pending(context, intent)
}
