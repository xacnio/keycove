// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.passkey

import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.autofill.TrustedBrowsers
import dev.xacnio.keycove.ui.UpdateQuestion
import dev.xacnio.keycove.ui.settings.MasterPasswordDialog
import dev.xacnio.keycove.ui.Palette
import android.os.SystemClock
import androidx.compose.material3.Text
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import uniffi.keycove_mobile.FillDoubt
import uniffi.keycove_mobile.fillDoubt
import uniffi.keycove_mobile.checkMasterPassword
import uniffi.keycove_mobile.KeycoveException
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.credentials.CreatePasswordRequest
import androidx.credentials.CreatePasswordResponse
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.GetCredentialResponse
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PasswordCredential
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.CreateCredentialCancellationException
import androidx.credentials.exceptions.CreateCredentialUnknownException
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialUnknownException
import androidx.credentials.exceptions.domerrors.InvalidStateError
import androidx.credentials.exceptions.domerrors.NotSupportedError
import androidx.credentials.exceptions.publickeycredential.CreatePublicKeyCredentialDomException
import androidx.credentials.provider.PendingIntentHandler
import androidx.fragment.app.FragmentActivity
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.autofill.Capture
import dev.xacnio.keycove.autofill.FillCheck
import dev.xacnio.keycove.autofill.appLabel
import dev.xacnio.keycove.keycoveWindow
import dev.xacnio.keycove.ui.BottomSheet
import dev.xacnio.keycove.ui.FillQuestion
import dev.xacnio.keycove.ui.KeycoveTheme
import dev.xacnio.keycove.ui.UnlockedOr
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.PasskeyRequest
import uniffi.keycove_mobile.SaveResult
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.passkeyAssert
import uniffi.keycove_mobile.passkeyRegister

/** Handles Keycove's Credential Manager entries; answers via [PendingIntentHandler]. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class PasskeyActivity : FragmentActivity() {
    private var answered = false

    /** The user unlocked the vault, or confirmed, for this very request. */
    private var verified = false

    override fun onCreate(savedInstanceState: Bundle?) {
        keycoveWindow()
        super.onCreate(savedInstanceState)
        val action = intent.getStringExtra(EXTRA_ACTION)
        // Restored after a rotation: whoever turned the screen isn't checked again.
        verified = savedInstanceState?.getBoolean(VERIFIED) ?: (!Session.open() || recentlyUnlocked())
        val site = intent.getStringExtra(EXTRA_SITE).orEmpty()
        val heading = when (action) {
            ACTION_GET, ACTION_PASSWORD_GET -> getString(R.string.passkey_unlock_to_sign_in, site)
            ACTION_CREATE -> getString(R.string.passkey_unlock_to_save, site)
            ACTION_PASSWORD_CREATE -> getString(R.string.unlock_to_save, site)
            else -> getString(R.string.passkey_sign_in_title)
        }
        setContent {
            KeycoveTheme {
                BottomSheet(onClosed = ::cancel) {
                    UnlockedOr(this, heading, compact = true) {
                        // A password for an app it isn't linked to: ask first.
                        var asking by remember { mutableStateOf(if (action == ACTION_PASSWORD_GET) question() else null) }
                        asking?.let { (item, question) ->
                            FillQuestion(question, item, onFill = { FillCheck.agreed(question); asking = null }, onCancel = ::cancel)
                            return@UnlockedOr
                        }
                        // An open vault says nothing about who holds the phone now.
                        var confirming by remember { mutableStateOf(!verified && wantsVerification(action)) }
                        if (confirming) {
                            Verify(getString(R.string.passkey_verify_title), site) {
                                verified = true
                                confirming = false
                            }
                            return@UnlockedOr
                        }
                        // A stored login that isn't linked to this app: name it before its password changes.
                        var updating by remember { mutableStateOf(if (action == ACTION_PASSWORD_CREATE) update() else null) }
                        updating?.let { update ->
                            UpdateQuestion(update.title, update.appName, update.packageName, onUpdate = { updating = null }, onCancel = ::cancel)
                            return@UnlockedOr
                        }
                        LaunchedEffect(Unit) {
                            when (action) {
                                ACTION_GET -> signIn()
                                ACTION_CREATE -> register()
                                ACTION_PASSWORD_GET -> fillPassword()
                                ACTION_PASSWORD_CREATE -> savePassword()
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

    private class Update(val title: String, val appName: String, val packageName: String)

    /** Null when nothing stored would change, or it changes a login that belongs to this app or site. */
    private fun update(): Update? {
        val request = PendingIntentHandler.retrieveProviderCreateCredentialRequest(intent) ?: return null
        val asked = request.callingRequest as? CreatePasswordRequest ?: return null
        val caller = Passwords.caller(this, request.callingAppInfo) ?: return null
        val name = appLabel(this, caller.packageName)
        val offer = runCatching { Capture(caller.pages, caller.packageName, name).offer(asked.id, asked.password) }.getOrNull() ?: return null
        val id = offer.id?.takeIf { offer.action == "update" } ?: return null
        val doubt = runCatching {
            fillDoubt(id, caller.pages, caller.packageName, TrustedBrowsers.signer(this, caller.packageName), false)
        }.getOrDefault(FillDoubt.APP_NAME)
        return if (doubt == null) null else Update(offer.existingTitle.orEmpty(), name, caller.packageName)
    }

    /** The site's `userVerification`: anything but "discouraged" is asked for, since many check it anyway. */
    private fun wantsVerification(action: String?): Boolean = when (action) {
        ACTION_GET -> PendingIntentHandler.retrieveProviderGetCredentialRequest(intent)
            ?.credentialOptions?.filterIsInstance<GetPublicKeyCredentialOption>()?.firstOrNull()
            ?.let { WebAuthn.getOptions(it.requestJson)?.verify } ?: false
        ACTION_CREATE -> (PendingIntentHandler.retrieveProviderCreateCredentialRequest(intent)?.callingRequest as? CreatePublicKeyCredentialRequest)
            ?.let { WebAuthn.createOptions(it.requestJson)?.verify } ?: false
        else -> false
    }

    /** Fingerprint or face, else the master password. */
    @Composable
    private fun Verify(title: String, site: String, onDone: () -> Unit) {
        var note by remember { mutableStateOf<String?>(null) }
        var typing by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) {
            Biometric.confirm(this@PasskeyActivity, title, onConfirmed = onDone, onPassword = { note = it; typing = true }, onCancel = ::cancel)
        }
        Box(Modifier.fillMaxWidth().height(160.dp))
        if (typing) {
            MasterPasswordDialog(
                title = title,
                text = getString(R.string.passkey_verify_text, site),
                action = getString(R.string.passkey_verify_action),
                onDismiss = ::cancel,
                check = { password ->
                    if (!checkMasterPassword(password, Keys.secretKey() ?: "")) throw KeycoveException.WrongCredentials("")
                },
                onDone = onDone,
                above = note?.let { text -> @Composable { Text(text, color = Palette.Warn, style = MaterialTheme.typography.bodySmall) } },
            )
        }
    }

    private fun question(): Pair<Item, FillCheck.Question>? {
        val request = PendingIntentHandler.retrieveProviderGetCredentialRequest(intent) ?: return null
        val caller = Passwords.caller(this, request.callingAppInfo) ?: return null
        val item = Passwords.logins(caller).firstOrNull { it.id == intent.getStringExtra(EXTRA_ITEM) } ?: return null
        return FillCheck.question(this, item, caller.packageName, caller.page)?.let { item to it }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(VERIFIED, verified)
    }

    private fun unlocked() {
        val request = PendingIntentHandler.retrieveBeginGetCredentialRequest(intent)
        val result = Intent()
        if (request != null) {
            Session.touch()
            if (verified) unlockedAt = SystemClock.elapsedRealtime()
            PendingIntentHandler.setBeginGetCredentialResponse(result, Passkeys.entries(this, request))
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
            val caller = Passwords.caller(this, request.callingAppInfo) ?: error("untrusted caller")
            val clientData = WebAuthn.clientData("webauthn.get", wanted.challenge, request.callingAppInfo, caller.page != null, option.clientDataHash)
            val signed = passkeyAssert(intent.getStringExtra(EXTRA_ITEM), null, wanted.rpId, clientData.hash, verified)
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
            val caller = Passwords.caller(this, request.callingAppInfo) ?: error("untrusted caller")
            val clientData = WebAuthn.clientData("webauthn.create", wanted.challenge, request.callingAppInfo, caller.page != null, asked.clientDataHash)
            // The core checks algorithms and excluded credentials, then creates and saves it.
            val outcome = passkeyRegister(
                PasskeyRequest(
                    rpId = wanted.rpId,
                    userName = wanted.userName,
                    displayName = wanted.displayName,
                    userHandle = wanted.userId,
                    clientDataHash = clientData.hash,
                    algorithms = wanted.algorithms,
                    excluded = wanted.excluded,
                    userVerified = verified,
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

    /** Reads the secret only now, and only if the caller would still be offered this login. */
    private fun fillPassword() {
        val result = Intent()
        try {
            val request = PendingIntentHandler.retrieveProviderGetCredentialRequest(intent) ?: error("no request")
            val itemId = intent.getStringExtra(EXTRA_ITEM) ?: error("no login")
            val caller = Passwords.caller(this, request.callingAppInfo) ?: error("untrusted caller")
            if (Passwords.logins(caller).none { it.id == itemId }) error("not a login for ${caller.packageName}")
            val login = credentials(itemId, true)
            if (login.password.isEmpty()) error("no password")
            Session.touch()
            // Picked for an app, not a browser page: remember the app.
            dev.xacnio.keycove.autofill.AppLinking.remember(this, itemId, caller.packageName, caller.page)
            PendingIntentHandler.setGetCredentialResponse(result, GetCredentialResponse(PasswordCredential(login.username, login.password)))
        } catch (failed: Exception) {
            Log.w("Keycove", "password sign-in failed", failed)
            PendingIntentHandler.setGetCredentialException(result, GetCredentialUnknownException(getString(R.string.password_fill_failed)))
        }
        answer(result)
    }

    /** Library capture rules, as autofill save. No prompt; never-save sites still refuse new logins. */
    private suspend fun savePassword() {
        val result = Intent()
        try {
            val request = PendingIntentHandler.retrieveProviderCreateCredentialRequest(intent) ?: error("no request")
            val asked = request.callingRequest as? CreatePasswordRequest ?: error("not a password")
            val caller = Passwords.caller(this, request.callingAppInfo) ?: error("untrusted caller")
            val capture = Capture(caller.pages, caller.packageName, appLabel(this, caller.packageName))
            val saved = Session.work { capture.save("", asked.id, asked.password) }
            if (saved.action == "refused") {
                val site = runCatching { capture.offer(asked.id, asked.password).site }.getOrNull() ?: caller.place(this)
                Toast.makeText(this, getString(R.string.password_never_save, site), Toast.LENGTH_LONG).show()
                PendingIntentHandler.setCreateCredentialException(result, CreateCredentialCancellationException())
            } else {
                // App-only login gets the app's icon.
                if (caller.page == null && saved.action == "added") dev.xacnio.keycove.LoginAppIcons.saved(this, caller.packageName)
                Session.reload()
                Session.touch()
                capture.linked(this, saved)
                PendingIntentHandler.setCreateCredentialResponse(result, CreatePasswordResponse())
                savedMessage(saved)?.let { Toast.makeText(this, it, Toast.LENGTH_SHORT).show() }
            }
        } catch (failed: Exception) {
            Log.w("Keycove", "password save failed", failed)
            PendingIntentHandler.setCreateCredentialException(result, CreateCredentialUnknownException(getString(R.string.password_save_failed)))
        }
        answer(result)
    }

    /** Null when nothing was written. */
    private fun savedMessage(saved: SaveResult): String? {
        val title = saved.title.ifBlank { null } ?: return null
        return when (saved.action) {
            "added" -> getString(R.string.save_done_added, title)
            "updated" -> getString(R.string.save_done_updated, title)
            "unchanged" -> getString(R.string.save_done_unchanged, title)
            else -> null
        }
    }

    private fun answer(result: Intent) {
        if (answered) return
        answered = true
        setResult(RESULT_OK, result)
        finish()
    }

    private fun cancel() {
        if (answered) return
        answered = true
        val result = Intent()
        when (intent.getStringExtra(EXTRA_ACTION)) {
            ACTION_GET, ACTION_PASSWORD_GET -> PendingIntentHandler.setGetCredentialException(result, GetCredentialCancellationException())
            ACTION_CREATE, ACTION_PASSWORD_CREATE -> PendingIntentHandler.setCreateCredentialException(result, CreateCredentialCancellationException())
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
        /** Unlocking to see the passkeys is part of the sign-in that follows: once, and only right after. */
        private var unlockedAt: Long? = null
        private const val SAME_SIGN_IN_MS = 60_000L

        private fun recentlyUnlocked(): Boolean {
            val at = unlockedAt ?: return false
            unlockedAt = null
            return SystemClock.elapsedRealtime() - at < SAME_SIGN_IN_MS
        }

        private const val EXTRA_ACTION = "action"
        private const val VERIFIED = "verified"
        private const val EXTRA_ITEM = "item"
        private const val EXTRA_SITE = "site"
        private const val ACTION_UNLOCK = "unlock"
        private const val ACTION_GET = "get"
        private const val ACTION_CREATE = "create"
        private const val ACTION_PASSWORD_GET = "password-get"
        private const val ACTION_PASSWORD_CREATE = "password-create"

        private fun base(context: Context, action: String) =
            Intent(context, PasskeyActivity::class.java).putExtra(EXTRA_ACTION, action)

        fun unlock(context: Context): Intent = base(context, ACTION_UNLOCK)

        fun get(context: Context, itemId: String, site: String): Intent =
            base(context, ACTION_GET).putExtra(EXTRA_ITEM, itemId).putExtra(EXTRA_SITE, site)

        fun create(context: Context, site: String): Intent = base(context, ACTION_CREATE).putExtra(EXTRA_SITE, site)

        /** [place] (host or app name) is only shown while unlocking. */
        fun passwordGet(context: Context, itemId: String, place: String): Intent =
            base(context, ACTION_PASSWORD_GET).putExtra(EXTRA_ITEM, itemId).putExtra(EXTRA_SITE, place)

        fun passwordCreate(context: Context, place: String): Intent = base(context, ACTION_PASSWORD_CREATE).putExtra(EXTRA_SITE, place)
    }
}
