// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.passkey

import android.app.PendingIntent
import android.content.Context
import android.os.Build
import android.os.CancellationSignal
import android.os.OutcomeReceiver
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.credentials.exceptions.ClearCredentialException
import androidx.credentials.exceptions.CreateCredentialException
import androidx.credentials.exceptions.CreateCredentialUnknownException
import androidx.credentials.exceptions.GetCredentialException
import androidx.credentials.exceptions.GetCredentialUnknownException
import androidx.credentials.provider.AuthenticationAction
import androidx.credentials.provider.BeginCreateCredentialRequest
import androidx.credentials.provider.BeginCreateCredentialResponse
import androidx.credentials.provider.BeginCreatePasswordCredentialRequest
import androidx.credentials.provider.BeginCreatePublicKeyCredentialRequest
import androidx.credentials.provider.BeginGetCredentialRequest
import androidx.credentials.provider.BeginGetCredentialResponse
import androidx.credentials.provider.BeginGetPasswordOption
import androidx.credentials.provider.BeginGetPublicKeyCredentialOption
import androidx.credentials.provider.CreateEntry
import androidx.credentials.provider.CredentialProviderService
import androidx.credentials.provider.ProviderClearCredentialStateRequest
import androidx.credentials.provider.PublicKeyCredentialEntry
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.findPasskeys
import java.time.Instant
import java.util.concurrent.atomic.AtomicInteger

/** Credential Manager provider (Android 14+); the work happens in [PasskeyActivity]. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class KeycoveCredentialService : CredentialProviderService() {
    override fun onBeginGetCredentialRequest(
        request: BeginGetCredentialRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<BeginGetCredentialResponse, GetCredentialException>,
    ) {
        try {
            val passkeys = request.beginGetCredentialOptions.filterIsInstance<BeginGetPublicKeyCredentialOption>()
            val passwords = request.beginGetCredentialOptions.filterIsInstance<BeginGetPasswordOption>()
            if (passkeys.isEmpty() && passwords.isEmpty()) {
                callback.onResult(BeginGetCredentialResponse.Builder().build())
                return
            }
            if (!Session.open()) {
                // Passkeys always offer to unlock; passwords only where the hints say unlocking may help.
                val caller = Passwords.caller(this, request.callingAppInfo)
                if (caller == null || (passkeys.isEmpty() && !Passwords.worthUnlocking(caller, passwords))) {
                    callback.onResult(BeginGetCredentialResponse.Builder().build())
                    return
                }
                val unlock = AuthenticationAction(getString(R.string.autofill_unlock), Passkeys.unlockIntent(this))
                callback.onResult(BeginGetCredentialResponse.Builder().addAuthenticationAction(unlock).build())
                return
            }
            Session.touch()
            callback.onResult(Passkeys.entries(this, request))
        } catch (failed: Exception) {
            Log.w("Keycove", "credential list failed", failed)
            callback.onError(GetCredentialUnknownException(failed.message.orEmpty()))
        }
    }

    override fun onBeginCreateCredentialRequest(
        request: BeginCreateCredentialRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<BeginCreateCredentialResponse, CreateCredentialException>,
    ) {
        try {
            if (request is BeginCreatePasswordCredentialRequest) {
                val caller = Passwords.caller(this, request.callingAppInfo)
                if (caller == null) {
                    callback.onResult(BeginCreateCredentialResponse.Builder().build())
                    return
                }
                val place = caller.place(this)
                val entry = CreateEntry.Builder(getString(R.string.app_name), Passwords.createIntent(this, place))
                    .setDescription(getString(R.string.password_create_description, place))
                    .build()
                callback.onResult(BeginCreateCredentialResponse.Builder().addCreateEntry(entry).build())
                return
            }
            if (request !is BeginCreatePublicKeyCredentialRequest) {
                callback.onResult(BeginCreateCredentialResponse.Builder().build())
                return
            }
            if (Passwords.caller(this, request.callingAppInfo) == null) {
                callback.onResult(BeginCreateCredentialResponse.Builder().build())
                return
            }
            val site = WebAuthn.createRpId(request.requestJson) ?: request.callingAppInfo?.packageName.orEmpty()
            val entry = CreateEntry.Builder(getString(R.string.app_name), Passkeys.createIntent(this, site))
                .setDescription(getString(R.string.passkey_create_description, site))
                .build()
            callback.onResult(BeginCreateCredentialResponse.Builder().addCreateEntry(entry).build())
        } catch (failed: Exception) {
            Log.w("Keycove", "credential create offer failed", failed)
            callback.onError(CreateCredentialUnknownException(failed.message.orEmpty()))
        }
    }

    override fun onClearCredentialStateRequest(
        request: ProviderClearCredentialStateRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<Void?, ClearCredentialException>,
    ) {
        callback.onResult(null)
    }
}

@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
object Passkeys {
    private val requestCodes = AtomicInteger(1)

    /** Mutable: the system adds the request. Each entry needs its own request code. */
    fun pending(context: Context, intent: android.content.Intent): PendingIntent =
        PendingIntent.getActivity(
            context, requestCodes.getAndIncrement(), intent,
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    fun unlockIntent(context: Context): PendingIntent = pending(context, PasskeyActivity.unlock(context))

    fun createIntent(context: Context, site: String): PendingIntent = pending(context, PasskeyActivity.create(context, site))

    /** Vault open: passkeys first, then passwords. */
    fun entries(context: Context, request: BeginGetCredentialRequest): BeginGetCredentialResponse {
        val response = BeginGetCredentialResponse.Builder()
        // An app sending an origin without being a known browser gets nothing.
        val caller = Passwords.caller(context, request.callingAppInfo) ?: return response.build()
        addEntries(context, request.beginGetCredentialOptions.filterIsInstance<BeginGetPublicKeyCredentialOption>(), response)
        val passwords = request.beginGetCredentialOptions.filterIsInstance<BeginGetPasswordOption>()
        if (passwords.isNotEmpty()) {
            Passwords.addEntries(context, caller, passwords, response)
        }
        return response.build()
    }

    private fun addEntries(context: Context, options: List<BeginGetPublicKeyCredentialOption>, response: BeginGetCredentialResponse.Builder) {
        for (option in options) {
            val wanted = WebAuthn.getOptions(option.requestJson) ?: continue
            // The core filters by `allowCredentials` (any when empty) and sorts.
            for (passkey in findPasskeys(wanted.rpId, wanted.allowed)) {
                val intent = PasskeyActivity.get(context, passkey.id, wanted.rpId)
                val name = passkey.userName.ifBlank { passkey.displayName }.ifBlank { passkey.title }
                val entry = PublicKeyCredentialEntry.Builder(context, name, pending(context, intent), option)
                    .apply {
                        passkey.displayName.takeIf { it.isNotBlank() && it != name }?.let { setDisplayName(it) }
                        if (passkey.usedAt > 0) setLastUsedTime(Instant.ofEpochMilli(passkey.usedAt))
                    }
                    .build()
                response.addCredentialEntry(entry)
            }
        }
    }
}
