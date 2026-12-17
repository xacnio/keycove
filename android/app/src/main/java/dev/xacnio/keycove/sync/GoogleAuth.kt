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
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Access to the hidden Drive app folder through Google Play services: the person picks an
 * account and allows it once, in the system's own sheet; later tokens come without asking.
 * Nothing long-lived is kept by Keycove (no refresh token): Play services holds the grant.
 */
object GoogleAuth {
    private const val DRIVE_APPDATA = "https://www.googleapis.com/auth/drive.appdata"

    private val request: AuthorizationRequest =
        AuthorizationRequest.builder().setRequestedScopes(listOf(Scope(DRIVE_APPDATA))).build()

    private val worker = Executors.newSingleThreadExecutor()

    /** Blocking: a fresh access token, or null when the person has to allow access again. */
    fun token(context: Context): String? {
        val result = Tasks.await(Identity.getAuthorizationClient(context).authorize(request), 30, TimeUnit.SECONDS)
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
     * Returns a function that asks for access, with the account sheet when needed, and calls
     * [onToken] with an access token, or [onError] with a message (null when the person backed out).
     */
    @Composable
    fun rememberSignIn(onToken: (String) -> Unit, onError: (String?) -> Unit): () -> Unit {
        val context = LocalContext.current
        val tokenCallback = rememberUpdatedState(onToken)
        val errorCallback = rememberUpdatedState(onError)
        val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
            if (result.resultCode != Activity.RESULT_OK) {
                errorCallback.value(null)
                return@rememberLauncherForActivityResult
            }
            try {
                val granted = Identity.getAuthorizationClient(context).getAuthorizationResultFromIntent(result.data ?: Intent())
                val token = granted.accessToken
                if (token != null) tokenCallback.value(token) else errorCallback.value(null)
            } catch (error: Exception) {
                errorCallback.value(describe(context, error))
            }
        }
        return remember(context) {
            // A kept token may belong to access withdrawn since (a disconnect, a reset, or from the
            // Google account): asked by hand, the old one is dropped first, so Google decides
            // again and shows its sheet when the access is gone.
            fun ask(again: Boolean) {
                Identity.getAuthorizationClient(context).authorize(request)
                    .addOnSuccessListener { result ->
                        val pending = result.pendingIntent
                        val token = result.accessToken
                        when {
                            result.hasResolution() && pending != null ->
                                launcher.launch(IntentSenderRequest.Builder(pending.intentSender).build())
                            token != null && !again -> worker.execute {
                                forget(context, token)
                                android.os.Handler(android.os.Looper.getMainLooper()).post { ask(again = true) }
                            }
                            token != null -> tokenCallback.value(token)
                            else -> errorCallback.value(null)
                        }
                    }
                    .addOnFailureListener { error -> errorCallback.value(describe(context, error)) }
            }
            { ask(again = false) }
        }
    }
}
