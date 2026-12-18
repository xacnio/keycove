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
import androidx.credentials.provider.BeginCreatePublicKeyCredentialRequest
import androidx.credentials.provider.BeginGetCredentialRequest
import androidx.credentials.provider.BeginGetCredentialResponse
import androidx.credentials.provider.BeginGetPublicKeyCredentialOption
import androidx.credentials.provider.CreateEntry
import androidx.credentials.provider.CredentialProviderService
import androidx.credentials.provider.ProviderClearCredentialStateRequest
import androidx.credentials.provider.PublicKeyCredentialEntry
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.passkeysFor
import java.time.Instant
import java.util.concurrent.atomic.AtomicInteger

/**
 * Keycove as a passkey provider in Android's Credential Manager (Android 14+: Settings ›
 * Passwords, passkeys & accounts). Offers the vault's passkeys when a site or app asks to sign
 * in, and "Save in Keycove" when one makes a new passkey. Locked, it offers "Unlock Keycove",
 * after which the passkeys are listed. The signing happens in [PasskeyActivity].
 */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class KeycoveCredentialService : CredentialProviderService() {
    override fun onBeginGetCredentialRequest(
        request: BeginGetCredentialRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<BeginGetCredentialResponse, GetCredentialException>,
    ) {
        try {
            val options = request.beginGetCredentialOptions.filterIsInstance<BeginGetPublicKeyCredentialOption>()
            if (options.isEmpty()) {
                callback.onResult(BeginGetCredentialResponse.Builder().build())
                return
            }
            if (!isUnlocked()) {
                val unlock = AuthenticationAction(getString(R.string.autofill_unlock), Passkeys.unlockIntent(this))
                callback.onResult(BeginGetCredentialResponse.Builder().addAuthenticationAction(unlock).build())
                return
            }
            Session.touch()
            callback.onResult(Passkeys.entries(this, options))
        } catch (failed: Exception) {
            Log.w("Keycove", "passkey list failed", failed)
            callback.onError(GetCredentialUnknownException(failed.message.orEmpty()))
        }
    }

    override fun onBeginCreateCredentialRequest(
        request: BeginCreateCredentialRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<BeginCreateCredentialResponse, CreateCredentialException>,
    ) {
        try {
            if (request !is BeginCreatePublicKeyCredentialRequest) {
                // Passwords are saved through the autofill service.
                callback.onResult(BeginCreateCredentialResponse.Builder().build())
                return
            }
            val site = WebAuthn.createRpId(request.requestJson) ?: request.callingAppInfo?.packageName.orEmpty()
            val entry = CreateEntry.Builder(getString(R.string.app_name), Passkeys.createIntent(this, site))
                .setDescription(getString(R.string.passkey_create_description, site))
                .build()
            callback.onResult(BeginCreateCredentialResponse.Builder().addCreateEntry(entry).build())
        } catch (failed: Exception) {
            Log.w("Keycove", "passkey create offer failed", failed)
            callback.onError(CreateCredentialUnknownException(failed.message.orEmpty()))
        }
    }

    override fun onClearCredentialStateRequest(
        request: ProviderClearCredentialStateRequest,
        cancellationSignal: CancellationSignal,
        callback: OutcomeReceiver<Void?, ClearCredentialException>,
    ) {
        // Keycove keeps no sign-in state for apps.
        callback.onResult(null)
    }
}

/** The entries Keycove offers, each opening [PasskeyActivity] with what it is for. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
object Passkeys {
    private val requestCodes = AtomicInteger(1)

    /** The system adds the request to these intents, so they must stay mutable. */
    private fun pending(context: Context, intent: android.content.Intent): PendingIntent =
        PendingIntent.getActivity(
            context, requestCodes.getAndIncrement(), intent,
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    fun unlockIntent(context: Context): PendingIntent = pending(context, PasskeyActivity.unlock(context))

    fun createIntent(context: Context, site: String): PendingIntent = pending(context, PasskeyActivity.create(context, site))

    /** The vault's passkeys for every sign-in request among [options] (the vault is open). */
    fun entries(context: Context, options: List<BeginGetPublicKeyCredentialOption>): BeginGetCredentialResponse {
        val response = BeginGetCredentialResponse.Builder()
        for (option in options) {
            val wanted = WebAuthn.getOptions(option.requestJson) ?: continue
            val passkeys = passkeysFor(wanted.rpId).filter { passkey ->
                wanted.allowed.isEmpty() || wanted.allowed.any { it.contentEquals(passkey.credentialId) }
            }
            for (passkey in passkeys) {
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
        return response.build()
    }
}
