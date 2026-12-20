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
import com.google.android.gms.common.api.Scope
import com.google.android.gms.tasks.Tasks
import uniffi.keycove_mobile.GoogleTokens
import uniffi.keycove_mobile.StoreException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Access to the hidden Drive app folder through Google Play services: the person picks an
 * account and allows it once, in the system's own sheet; later tokens come without asking.
 * Nothing long-lived is kept by Keycove (no refresh token): Play services holds the grant.
 */
object GoogleAuth {
    private const val DRIVE_APPDATA = "https://www.googleapis.com/auth/drive.appdata"

    /** Each profile keeps its own account (named by Profiles.scoped): its vault may sync with another one. */
    const val PREFS = "google_auth"
    private const val ACCOUNT = "account"

    /** Access for [account] (a Google address), or for whichever account Play services last used. */
    private fun request(account: String?): AuthorizationRequest =
        AuthorizationRequest.builder()
            .setRequestedScopes(listOf(Scope(DRIVE_APPDATA)))
            .apply { if (account != null) setAccount(android.accounts.Account(account, "com.google")) }
            .build()

    /** The account the person picked last, so later tokens are for it and not another one on the phone. */
    private fun chosen(context: Context): String? =
        context.getSharedPreferences(dev.xacnio.keycove.Profiles.scoped(PREFS), Context.MODE_PRIVATE).getString(ACCOUNT, null)

    private fun choose(context: Context, account: String) {
        context.getSharedPreferences(dev.xacnio.keycove.Profiles.scoped(PREFS), Context.MODE_PRIVATE).edit().putString(ACCOUNT, account).apply()
    }

    private val worker = Executors.newSingleThreadExecutor()

    /** Blocking: a fresh access token, or null when the person has to allow access again. */
    fun token(context: Context): String? {
        val result = Tasks.await(Identity.getAuthorizationClient(context).authorize(request(chosen(context))), 30, TimeUnit.SECONDS)
        return if (result.hasResolution()) null else result.accessToken
    }

    /**
     * Blocking: forgets an access token Play services keeps (it hands the same one out until it
     * expires, also after the access was withdrawn at Google). Best effort.
     */
    fun forget(context: Context, token: String) {
        try {
            GoogleAuthUtil.clearToken(context, token)
        } catch (_: Exception) {
        }
    }

    /** Blocking: a new access token in place of one Google refused (401). */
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
     * Returns a function that asks for access and calls [onToken] with an access token, or
     * [onError] with a message (null when the person backed out). With `pick` the system's
     * account list comes first, so the person chooses (or adds) the Google account; without it
     * the account picked last is asked again (to allow access again).
     */
    @Composable
    fun rememberSignIn(onToken: (String) -> Unit, onError: (String?) -> Unit): (pick: Boolean) -> Unit {
        val context = LocalContext.current
        val tokenCallback = rememberUpdatedState(onToken)
        val errorCallback = rememberUpdatedState(onError)
        // The account being asked for; kept as the chosen one once access came.
        val asking = remember { arrayOfNulls<String>(1) }
        val granted: (String) -> Unit = { token ->
            asking[0]?.let { choose(context, it) }
            tokenCallback.value(token)
        }
        val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
            if (result.resultCode != Activity.RESULT_OK) {
                errorCallback.value(null)
                return@rememberLauncherForActivityResult
            }
            try {
                val answer = Identity.getAuthorizationClient(context).getAuthorizationResultFromIntent(result.data ?: Intent())
                val token = answer.accessToken
                if (token != null) granted(token) else errorCallback.value(null)
            } catch (error: Exception) {
                errorCallback.value(describe(context, error))
            }
        }
        val ask = remember(context) {
            // A kept token may belong to access withdrawn since (a disconnect, a reset, or from the
            // Google account): asked by hand, the old one is dropped first, so Google decides
            // again and shows its sheet when the access is gone.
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
                            else -> errorCallback.value(null)
                        }
                    }
                    .addOnFailureListener { error -> errorCallback.value(describe(context, error)) }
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
                    // Play services' own list (it follows the phone's dark mode; the system's does not).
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

/**
 * Google's access tokens for the Rust Drive store (`googleDriveStore`), from Play services. Called
 * on the sync thread, never the main one. [first] is the token the sign-in just gave, used once.
 */
internal class PlayTokens(private val context: Context, first: String?) : GoogleTokens {
    @Volatile private var first: String? = first

    /** The last token handed out, to drop from Play services' cache after a disconnect revoked it. */
    @Volatile var last: String? = null
        private set

    override fun accessToken(refused: String?): String {
        if (refused != null) {
            // Play services hands the same token out until it expires, also after Google refused it.
            GoogleAuth.forget(context, refused)
            if (first == refused) first = null
        }
        val kept = first
        first = null
        val handed = kept ?: fetch() ?: throw StoreException.SignedOut()
        last = handed
        return handed
    }

    /** A fresh token, or null when the person has to allow access again. */
    private fun fetch(): String? = try {
        GoogleAuth.token(context)
    } catch (failed: Exception) {
        throw StoreException.Offline(failed.message ?: failed.javaClass.simpleName)
    }

    /** Blocking: forgets the last token in Play services (after the access was withdrawn). */
    fun forgetLast() {
        last?.let { GoogleAuth.forget(context, it) }
        last = null
    }
}
