// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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

/** Logins as Credential Manager passwords (Android 14+). Matching as in autofill. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
object Passwords {
    /** [page]: what a browser speaks for, else null. With a page the library ignores [packageName]. */
    class Caller(val packageName: String, val page: String?) {
        fun place(context: Context): String = page?.let(::placeOf) ?: appLabel(context, packageName)

        val pages: List<String> get() = listOfNotNull(page)
    }

    /**
     * Null when the caller can't be trusted with any password. Any app may send an origin, so it counts
     * only for browsers on Google's privileged list, checked by package and signing cert
     * (`CallingAppInfo.getOrigin`). An app spoofing an origin gets nothing.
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

    /** Bundled copy of `gstatic.com/gpm-passkeys-privileged-apps/apps.json`. */
    private fun allowlist(context: Context): String =
        allowlist ?: context.resources.openRawResource(R.raw.privileged_browsers)
            .bufferedReader().use { it.readText() }
            .also { allowlist = it }

    /** Not in apps excluded from suggestions, nor where [LoginHints] say nothing. No hints: offer. */
    fun worthUnlocking(caller: Caller?, options: List<BeginGetPasswordOption>): Boolean {
        if (options.isEmpty() || caller == null) return false
        if (ExcludedApps.isExcluded(caller.packageName, ExcludedApps.Part.Fill)) return false
        return LoginHints.hinted(caller.pages, caller.packageName) != false
    }

    /** Vault open. Filtered by the option's `allowedUserIds` when given; none in excluded apps. */
    fun logins(caller: Caller, allowed: Set<String> = emptySet()): List<Item> {
        if (ExcludedApps.isExcluded(caller.packageName, ExcludedApps.Part.Fill)) return emptyList()
        val found = runCatching { findLogins(caller.page, caller.packageName) }.getOrDefault(emptyList())
            .filter { it.kind == "login" }
        if (allowed.isEmpty()) return found
        val wanted = allowed.map { it.trim().lowercase(Locale.ROOT) }.toSet()
        return found.filter { it.subtitle.trim().lowercase(Locale.ROOT) in wanted }
    }

    /** The password is read only once an entry is picked. */
    fun addEntries(context: Context, caller: Caller?, options: List<BeginGetPasswordOption>, response: BeginGetCredentialResponse.Builder) {
        caller ?: return
        for (option in options) {
            for (login in logins(caller, option.allowedUserIds)) {
                // The main line must not be empty.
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

    /** Shares Passkeys' request codes so no two entries collide. */
    private fun pending(context: Context, intent: Intent): PendingIntent = Passkeys.pending(context, intent)
}
