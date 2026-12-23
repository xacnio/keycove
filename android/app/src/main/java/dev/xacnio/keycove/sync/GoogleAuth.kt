// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.sync

import android.app.Activity
import android.content.Context
import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import dev.xacnio.keycove.R
import com.google.android.gms.auth.GoogleAuthUtil
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.ApiException
import com.google.android.gms.common.api.CommonStatusCodes
import com.google.android.gms.common.api.Scope
import com.google.android.gms.tasks.Tasks
import dev.xacnio.keycove.Problems
import uniffi.keycove_mobile.GoogleTokens
import uniffi.keycove_mobile.StoreException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Drive app folder access via Play services, which holds the grant (no refresh token here). */
object GoogleAuth {
    private const val DRIVE_APPDATA = "https://www.googleapis.com/auth/drive.appdata"

    /** Per profile (Profiles.scoped): each vault may sync with another account. */
    const val PREFS = "google_auth"
    private const val ACCOUNT = "account"

    /** Null [account] uses whichever account Play services last used. */
    private fun request(account: String?): AuthorizationRequest =
        AuthorizationRequest.builder()
            .setRequestedScopes(listOf(Scope(DRIVE_APPDATA)))
            .apply { if (account != null) setAccount(android.accounts.Account(account, "com.google")) }
            .build()

    /** So later tokens are for it, not another account on the phone. */
    private fun chosen(context: Context): String? =
        context.getSharedPreferences(dev.xacnio.keycove.Profiles.scoped(PREFS), Context.MODE_PRIVATE).getString(ACCOUNT, null)

    private fun choose(context: Context, account: String) {
        context.getSharedPreferences(dev.xacnio.keycove.Profiles.scoped(PREFS), Context.MODE_PRIVATE).edit().putString(ACCOUNT, account).apply()
    }

    private val worker = Executors.newSingleThreadExecutor()

    /** Blocking. Null when access must be granted again. */
    fun token(context: Context): String? {
        val result = Tasks.await(Identity.getAuthorizationClient(context).authorize(request(chosen(context))), 30, TimeUnit.SECONDS)
        return if (result.hasResolution()) null else result.accessToken
    }

    /** Blocking, best effort. Play services reuses a token until expiry, even after revocation. */
    fun forget(context: Context, token: String) {
        try {
            GoogleAuthUtil.clearToken(context, token)
        } catch (_: Exception) {
        }
    }

    /** Blocking. Replaces a token Google refused (401). */
    fun renewed(context: Context, refused: String): String? {
        forget(context, refused)
        return token(context)
    }

    fun describe(context: Context, error: Throwable): String = when (error) {
        is ApiException -> context.getString(R.string.drive_sign_in_failed, "${error.statusCode}")
        is java.util.concurrent.ExecutionException -> describe(context, error.cause ?: error)
        else -> error.message ?: error.javaClass.simpleName
    }

    /**
     * The reason in a sheet Google closed, null if it gave none. It reports a cancel not only when the
     * user backs out but also when it refuses the app, such as a signing key missing from the OAuth clients.
     */
    private fun refusal(context: Context, data: Intent?): ApiException? = try {
        if (data != null) Identity.getAuthorizationClient(context).getAuthorizationResultFromIntent(data)
        null
    } catch (error: ApiException) {
        error.takeIf { it.statusCode != CommonStatusCodes.CANCELED }
    }

    /** `pick` shows the account list first, else re-asks the last one. [onError] null: left the account list. */
    @Composable
    fun rememberSignIn(onToken: (String) -> Unit, onError: (String?) -> Unit): (pick: Boolean) -> Unit {
        val context = LocalContext.current
        val tokenCallback = rememberUpdatedState(onToken)
        val errorCallback = rememberUpdatedState(onError)
        val asking = remember { arrayOfNulls<String>(1) }
        val granted: (String) -> Unit = { token ->
            asking[0]?.let { choose(context, it) }
            tokenCallback.value(token)
        }
        val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
            if (result.resultCode != Activity.RESULT_OK) {
                val refused = refusal(context, result.data)
                if (refused != null) Problems.note("sync", "google-sign-in", refused)
                errorCallback.value(refused?.let { describe(context, it) } ?: context.getString(R.string.drive_no_access))
                return@rememberLauncherForActivityResult
            }
            try {
                val answer = Identity.getAuthorizationClient(context).getAuthorizationResultFromIntent(result.data ?: Intent())
                val token = answer.accessToken
                if (token != null) granted(token) else errorCallback.value(context.getString(R.string.drive_no_access))
            } catch (error: Exception) {
                Problems.note("sync", "google-sign-in", error)
                errorCallback.value(describe(context, error))
            }
        }
        val ask = remember(context) {
            // A cached token may be revoked: drop it first so Google decides again and shows its sheet.
            lateinit var self: (Boolean) -> Unit
            self = { again ->
                Identity.getAuthorizationClient(context).authorize(request(asking[0]))
                    .addOnSuccessListener { result ->
                        val pending = result.pendingIntent
                        val token = result.accessToken
                        when {
                            result.hasResolution() && pending != null ->
                                launcher.launch(IntentSenderRequest.Builder(pending.intentSender).build())
                            token != null && !again -> worker.execute {
                                forget(context, token)
                                android.os.Handler(android.os.Looper.getMainLooper()).post { self(true) }
                            }
                            token != null -> granted(token)
                            else -> errorCallback.value(context.getString(R.string.drive_no_access))
                        }
                    }
                    .addOnFailureListener { error ->
                        Problems.note("sync", "google-sign-in", error)
                        errorCallback.value(describe(context, error))
                    }
            }
            self
        }
        val picker = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val name = result.data?.getStringExtra(android.accounts.AccountManager.KEY_ACCOUNT_NAME)
            if (result.resultCode != Activity.RESULT_OK || name == null) {
                errorCallback.value(null)
                return@rememberLauncherForActivityResult
            }
            asking[0] = name
            ask(false)
        }
        return remember(context) {
            { pick ->
                if (pick) {
                    val current = chosen(context)?.let { android.accounts.Account(it, "com.google") }
                    // Play services' picker follows dark mode; the system's does not.
                    val intent = com.google.android.gms.common.AccountPicker.newChooseAccountIntent(
                        com.google.android.gms.common.AccountPicker.AccountChooserOptions.Builder()
                            .setAllowableAccountsTypes(listOf("com.google"))
                            .setAlwaysShowAccountPicker(true)
                            .apply { if (current != null) setSelectedAccount(current) }
                            .build(),
                    )
                    try {
                        picker.launch(intent)
                    } catch (_: android.content.ActivityNotFoundException) {
                        asking[0] = null
                        ask(false)
                    }
                } else {
                    asking[0] = chosen(context)
                    ask(false)
                }
            }
        }
    }
}

/** Tokens for the Rust Drive store, on the sync thread. [first] is the sign-in token, used once. */
internal class PlayTokens(private val context: Context, first: String?) : GoogleTokens {
    @Volatile private var first: String? = first

    /** Dropped from Play services' cache after a revoke. */
    @Volatile var last: String? = null
        private set

    override fun accessToken(refused: String?): String {
        if (refused != null) {
            // Play services hands out the same token until expiry, even after Google refused it.
            GoogleAuth.forget(context, refused)
            if (first == refused) first = null
        }
        val kept = first
        first = null
        val handed = kept ?: fetch() ?: throw StoreException.SignedOut()
        last = handed
        return handed
    }

    /** Null when access must be granted again. */
    private fun fetch(): String? = try {
        GoogleAuth.token(context)
    } catch (failed: Exception) {
        Problems.note("sync", "google-token", failed)
        throw StoreException.Offline(failed.message ?: failed.javaClass.simpleName)
    }

    /** Blocking. */
    fun forgetLast() {
        last?.let { GoogleAuth.forget(context, it) }
        last = null
    }
}
