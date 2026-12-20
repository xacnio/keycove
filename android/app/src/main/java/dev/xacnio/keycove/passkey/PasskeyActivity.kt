package dev.xacnio.keycove.passkey

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.annotation.RequiresApi
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.GetCredentialResponse
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.CreateCredentialCancellationException
import androidx.credentials.exceptions.CreateCredentialUnknownException
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialUnknownException
import androidx.credentials.exceptions.domerrors.InvalidStateError
import androidx.credentials.exceptions.domerrors.NotSupportedError
import androidx.credentials.exceptions.publickeycredential.CreatePublicKeyCredentialDomException
import androidx.credentials.provider.BeginGetPublicKeyCredentialOption
import androidx.credentials.provider.PendingIntentHandler
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.PasskeyRequest
import uniffi.keycove_mobile.passkeyAssert
import uniffi.keycove_mobile.passkeyRegister

/**
 * What a Credential Manager entry of Keycove opens: unlocks the vault when needed, then signs in
 * with the passkey picked, saves a new passkey, or (after "Unlock Keycove") lists the passkeys.
 * The answer goes back to the system through [PendingIntentHandler].
 */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class PasskeyActivity : FragmentActivity() {
    private var answered = false

    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val action = intent.getStringExtra(EXTRA_ACTION)
        val site = intent.getStringExtra(EXTRA_SITE).orEmpty()
        val heading = when (action) {
            ACTION_GET -> getString(R.string.passkey_unlock_to_sign_in, site)
            ACTION_CREATE -> getString(R.string.passkey_unlock_to_save, site)
            else -> getString(R.string.passkey_sign_in_title)
        }
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::cancel) {
                    UnlockedOr(this, heading, compact = true) {
                        LaunchedEffect(Unit) {
                            when (action) {
                                ACTION_GET -> signIn()
                                ACTION_CREATE -> register()
                                else -> unlocked()
                            }
                        }
                        Box(Modifier.fillMaxWidth().height(160.dp), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                    }
                }
            }
        }
    }

    /** After "Unlock Keycove": the passkeys the request can use, now that the vault is open. */
    private fun unlocked() {
        val request = PendingIntentHandler.retrieveBeginGetCredentialRequest(intent)
        val result = Intent()
        if (request != null) {
            val options = request.beginGetCredentialOptions.filterIsInstance<BeginGetPublicKeyCredentialOption>()
            PendingIntentHandler.setBeginGetCredentialResponse(result, Passkeys.entries(this, options))
            answer(result)
        } else {
            cancel()
        }
    }

    private fun signIn() {
        val result = Intent()
        try {
            val request = PendingIntentHandler.retrieveProviderGetCredentialRequest(intent) ?: error("no request")
            val option = request.credentialOptions.filterIsInstance<GetPublicKeyCredentialOption>().firstOrNull() ?: error("no passkey request")
            val wanted = WebAuthn.getOptions(option.requestJson) ?: error("unreadable request")
            val clientData = WebAuthn.clientData("webauthn.get", wanted.challenge, request.callingAppInfo, option.clientDataHash)
            val signed = passkeyAssert(intent.getStringExtra(EXTRA_ITEM), null, wanted.rpId, clientData.hash)
            Session.touch()
            val credential = PublicKeyCredential(WebAuthn.assertionJson(signed, clientData))
            PendingIntentHandler.setGetCredentialResponse(result, GetCredentialResponse(credential))
        } catch (failed: Exception) {
            Log.w("Keycove", "passkey sign-in failed", failed)
            PendingIntentHandler.setGetCredentialException(result, GetCredentialUnknownException(getString(R.string.passkey_failed)))
        }
        answer(result)
    }

    private fun register() {
        val result = Intent()
        try {
            val request = PendingIntentHandler.retrieveProviderCreateCredentialRequest(intent) ?: error("no request")
            val asked = request.callingRequest as? CreatePublicKeyCredentialRequest ?: error("not a passkey")
            val wanted = WebAuthn.createOptions(asked.requestJson) ?: error("unreadable request")
            val clientData = WebAuthn.clientData("webauthn.create", wanted.challenge, request.callingAppInfo, asked.clientDataHash)
            // The core checks the algorithms and the excluded credentials, then makes and saves it.
            val outcome = passkeyRegister(
                PasskeyRequest(
                    rpId = wanted.rpId,
                    userName = wanted.userName,
                    displayName = wanted.displayName,
                    userHandle = wanted.userId,
                    clientDataHash = clientData.hash,
                    algorithms = wanted.algorithms,
                    excluded = wanted.excluded,
                ),
            )
            val made = outcome.registration
            when {
                outcome.outcome == "unsupported" -> PendingIntentHandler.setCreateCredentialException(
                    result, CreatePublicKeyCredentialDomException(NotSupportedError(), outcome.message.ifBlank { getString(R.string.passkey_failed) }),
                )
                outcome.outcome == "excluded" -> PendingIntentHandler.setCreateCredentialException(
                    result, CreatePublicKeyCredentialDomException(InvalidStateError(), outcome.message.ifBlank { getString(R.string.passkey_exists) }),
                )
                made == null -> error("no passkey made: ${outcome.outcome}")
                else -> {
                    Session.reload()
                    Session.touch()
                    PendingIntentHandler.setCreateCredentialResponse(
                        result, CreatePublicKeyCredentialResponse(WebAuthn.registrationJson(made, clientData)),
                    )
                    Toast.makeText(this, getString(R.string.passkey_saved, made.rpId), Toast.LENGTH_SHORT).show()
                }
            }
        } catch (failed: Exception) {
            Log.w("Keycove", "passkey registration failed", failed)
            PendingIntentHandler.setCreateCredentialException(result, CreateCredentialUnknownException(getString(R.string.passkey_failed)))
        }
        answer(result)
    }

    private fun answer(result: Intent) {
        if (answered) return
        answered = true
        setResult(RESULT_OK, result)
        finish()
    }

    /** Closed without an answer: the request was cancelled. */
    private fun cancel() {
        if (answered) return
        answered = true
        val result = Intent()
        when (intent.getStringExtra(EXTRA_ACTION)) {
            ACTION_GET -> PendingIntentHandler.setGetCredentialException(result, GetCredentialCancellationException())
            ACTION_CREATE -> PendingIntentHandler.setCreateCredentialException(result, CreateCredentialCancellationException())
            else -> {
                setResult(RESULT_CANCELED)
                finish()
                return
            }
        }
        setResult(RESULT_OK, result)
        finish()
    }

    companion object {
        private const val EXTRA_ACTION = "action"
        private const val EXTRA_ITEM = "item"
        private const val EXTRA_SITE = "site"
        private const val ACTION_UNLOCK = "unlock"
        private const val ACTION_GET = "get"
        private const val ACTION_CREATE = "create"

        private fun base(context: Context, action: String) =
            Intent(context, PasskeyActivity::class.java).putExtra(EXTRA_ACTION, action)

        fun unlock(context: Context): Intent = base(context, ACTION_UNLOCK)

        fun get(context: Context, itemId: String, site: String): Intent =
            base(context, ACTION_GET).putExtra(EXTRA_ITEM, itemId).putExtra(EXTRA_SITE, site)

        fun create(context: Context, site: String): Intent = base(context, ACTION_CREATE).putExtra(EXTRA_SITE, site)
    }
}
