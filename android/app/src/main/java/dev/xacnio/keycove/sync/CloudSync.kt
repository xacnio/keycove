package dev.xacnio.keycove.sync

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Base64
import androidx.browser.customtabs.CustomTabsIntent
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.CloudKitSignIn
import uniffi.keycove_mobile.LegacySyncPrefs
import uniffi.keycove_mobile.LookHost
import uniffi.keycove_mobile.PendingUpload
import uniffi.keycove_mobile.RemoteStore
import uniffi.keycove_mobile.RoundOutcome
import uniffi.keycove_mobile.SyncEngine
import uniffi.keycove_mobile.SyncException
import uniffi.keycove_mobile.SyncLook
import uniffi.keycove_mobile.SyncProvider
import uniffi.keycove_mobile.finishVaultReplacement
import uniffi.keycove_mobile.googleDriveStore
import uniffi.keycove_mobile.icloudConfigured
import uniffi.keycove_mobile.icloudSessionFromToken
import uniffi.keycove_mobile.icloudStore
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.migrateSyncState
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import uniffi.keycove_mobile.findVaults as findVaultsIn

/**
 * Sync through one provider (Google Drive or iCloud, docs/sync.md) with the shared Rust engine
 * (`SyncEngine` in keycove-mobile): it lists, merges, uploads, shares the look and spots another
 * vault in the account; this object schedules rounds, keeps the engine's state and the store's
 * session, and tells the screens how it went.
 *
 * Rounds run only while the vault is open (a snapshot needs the vault key): when it opens, a
 * few seconds after a change, every few minutes while open, and right before it locks.
 *
 * Every engine and store call blocks (the store calls back into [PlayTokens] and [LookBridge]):
 * they all run on [worker], one background thread, never the main one.
 */
object CloudSync {
    data class Status(
        /** Where the vault syncs; null when it does not. */
        val provider: Provider? = null,
        /** The account, when the provider tells it (the Google address). */
        val account: String = "",
        val busy: Boolean = false,
        val lastSync: Long = 0,
        val error: String? = null,
        /** The provider wants the person to sign in again (from the settings). */
        val needsSignIn: Boolean = false,
        /** Other vaults in the account: rounds stop until the person picks which one stays. */
        val conflict: List<OtherVault> = emptyList(),
    ) {
        val connected: Boolean get() = provider != null
    }

    /** A different vault synced into the same account; the newest comes first in a list. */
    data class OtherVault(
        val id: String,
        val devices: Int,
        val modified: String,
        /** Bytes of its newest encrypted snapshot (the database, not the item count). */
        val size: Long = 0,
        /** Whether it needs a Secret Key (false for a password-only vault). */
        val needsSecretKey: Boolean = true,
    )

    private const val SOON_MS = 4_000L
    private const val EVERY_MS = 3 * 60_000L
    /** How long the lock waits for this phone's last snapshot to be ready (not sent). */
    private const val FLUSH_WAIT_MS = 1_500L

    // Prefs. The engine's state is no secret (file ids and times); the session is sealed by Keys.
    private const val PROVIDER = "cloud_provider"
    private const val ACCOUNT = "cloud_account"
    private const val STATE = "cloud_state"

    /** What the phones kept before the engine (migrated once, then removed). */
    private val LEGACY = listOf(
        "drive_connected", "sync_provider", "drive_email", "drive_seen", "drive_uploaded", "drive_last_sync",
        "look_seen", "look_remote", "look_remote_changed_at", "look_remote_sha",
    )

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())

    /** The one thread every engine and store call runs on. */
    private val worker = Executors.newSingleThreadExecutor { work -> Thread(work, "keycove-sync").apply { isDaemon = true } }
    private val dispatcher = worker.asCoroutineDispatcher()

    /** Apple's browser sign-in waits here (up to five minutes), not in the way of rounds. */
    private val signer = Executors.newSingleThreadExecutor { work -> Thread(work, "keycove-icloud-sign-in").apply { isDaemon = true } }

    private val roundLater = Runnable { start() }

    // Only touched on [worker].
    private var engine: SyncEngine? = null
    private var tokens: PlayTokens? = null

    private val _status = MutableStateFlow(Status())
    val status: StateFlow<Status> = _status

    /** Whether this build can sync with iCloud (it carries the CloudKit API token). */
    val icloudAvailable: Boolean by lazy { runCatching { icloudConfigured() }.getOrDefault(false) }

    private fun prefs() = Session.prefs()

    fun init(context: Context) {
        app = context.applicationContext
        migrate()
        val provider = Provider.of(prefs().getString(PROVIDER, null))
        _status.value = Status(provider = provider, account = prefs().getString(ACCOUNT, null).orEmpty())
        if (provider != null) {
            worker.execute {
                val engine = engine()
                resume(engine, provider)
                val last = engine.lastSync() ?: 0L
                _status.value = _status.value.copy(lastSync = last)
            }
        }
    }

    val connected: Boolean get() = _status.value.connected

    /** A round in a few seconds, merged with any other asked for meanwhile. */
    fun soon() {
        if (!connected) return
        handler.removeCallbacks(roundLater)
        handler.postDelayed(roundLater, SOON_MS)
    }

    /** A round now, from the settings. */
    fun now() {
        handler.removeCallbacks(roundLater)
        start()
    }

    private fun start() {
        val provider = _status.value.provider ?: return
        if (!isUnlocked() || _status.value.busy || _status.value.conflict.isNotEmpty()) return
        _status.value = _status.value.copy(busy = true)
        worker.execute {
            var outcome: RoundOutcome? = null
            var signedOut = false
            var last: Long? = null
            val error: String? = try {
                val engine = engine()
                resume(engine, provider)
                if (!engine.isConnected()) {
                    signedOut = true
                    app.getString(provider.needsSignIn)
                } else {
                    val round = engine.round()
                    outcome = round
                    round.mergeProblem
                }
            } catch (failed: Exception) {
                signedOut = failed is SyncException.SignedOut
                describe(failed)
            } finally {
                engine?.let {
                    persist(it)
                    last = it.lastSync()
                }
            }
            handler.post {
                if (_status.value.provider != provider) return@post
                val round = outcome
                if (round != null && (round.changed || round.passwordChanged)) Session.reload(quiet = true)
                _status.value = _status.value.copy(
                    busy = false,
                    error = error,
                    lastSync = last ?: _status.value.lastSync,
                    needsSignIn = signedOut,
                    conflict = round?.others?.map { OtherVault(it.vaultId, it.devices.toInt(), it.modified, it.size.toLong(), it.needsSecretKey) } ?: _status.value.conflict,
                )
                handler.removeCallbacks(roundLater)
                if (isUnlocked()) handler.postDelayed(roundLater, EVERY_MS)
            }
        }
    }

    /**
     * Uploads this phone's snapshot before the vault locks, if it changed since the last one and
     * a round checked the account in this run. The snapshot is made (on the sync thread) while
     * the vault is still open, briefly waited for, and sent after the lock.
     */
    fun beforeLock() {
        handler.removeCallbacks(roundLater)
        if (!connected || !isUnlocked() || _status.value.busy || _status.value.conflict.isNotEmpty()) return
        val prepared: Future<PendingUpload?> = worker.submit(Callable { engine?.prepareFlush() })
        val pending: PendingUpload? = try {
            prepared.get(FLUSH_WAIT_MS, TimeUnit.MILLISECONDS)
        } catch (_: Exception) {
            // Busy, or it failed: the next round uploads it.
            prepared.cancel(false)
            return
        }
        if (pending == null) return
        worker.execute {
            try {
                pending.send()
            } catch (_: Exception) {
                // The next round uploads it.
            } finally {
                pending.close()
                engine?.let { persist(it) }
            }
        }
    }

    // ---- The engine (on [worker] only) ----

    private object LookBridge : LookHost {
        override fun current(): SyncLook? {
            if (!Look.sync) return null
            val choice = Look.choice
            return SyncLook(
                accent = choice.accent,
                wallpaper = choice.wallpaper,
                changedAt = choice.changedAt,
                pictureSha256 = null,
                pictureBlur = choice.blur.coerceIn(0, 100).toUByte(),
                pictureDim = choice.dim.coerceIn(0, 100).toUByte(),
                hiddenKinds = choice.hiddenKinds,
            )
        }

        override fun picture(name: String): ByteArray? =
            try {
                Look.pictureFile(name)?.takeIf { it.isFile }?.readBytes()
            } catch (_: Exception) {
                null
            }

        override fun savePicture(name: String, bytes: ByteArray): Boolean = Look.savePicture(name, bytes)

        override fun adopt(look: SyncLook, pictureReady: Boolean) {
            val remote = Look.Remote(look.accent, look.wallpaper, look.changedAt, look.pictureBlur?.toInt(), look.pictureDim?.toInt(), look.hiddenKinds)
            val seen = Look.choice.changedAt
            // Not over a change made here meanwhile: the next round decides again.
            handler.post { if (Look.choice.changedAt == seen) Look.adopt(remote, pictureReady) }
        }

        override fun markChanged(changedAt: Long) {
            handler.post { if (Look.choice.changedAt == 0L) Look.markChanged(changedAt) }
        }
    }

    private fun engine(): SyncEngine = engine ?: SyncEngine(keptState(), LookBridge).also { engine = it }

    private fun keptState(): ByteArray? =
        prefs().getString(STATE, null)?.let { runCatching { Base64.decode(it, Base64.NO_WRAP) }.getOrNull() }

    /** After a start: the store again, from what was kept. Leaves the engine unconnected when it can't. */
    private fun resume(engine: SyncEngine, provider: Provider) {
        if (engine.isConnected()) return
        val store: RemoteStore? = try {
            when (provider) {
                Provider.Google -> {
                    val source = PlayTokens(app, null)
                    tokens = source
                    googleDriveStore(source, prefs().getString(ACCOUNT, null))
                }
                Provider.ICloud -> Keys.syncSession(provider.id)?.let { icloudStore(it) }
            }
        } catch (_: Exception) {
            null
        }
        if (store != null) engine.resume(store)
    }

    /** Keeps the engine's state and a session the store renewed, unless sync was turned off meanwhile. */
    private fun persist(engine: SyncEngine) {
        val provider = _status.value.provider ?: return
        try {
            prefs().edit().putString(STATE, Base64.encodeToString(engine.state(), Base64.NO_WRAP)).apply()
            engine.takeSession()?.let { Keys.saveSyncSession(provider.id, it) }
        } catch (_: Exception) {
        }
    }

    // ---- Connecting ----

    /**
     * Blocking: Google Drive with the access token the sign-in just gave; asks Google for the
     * account's address. Call it off the main thread ([findVaults] and [connectGoogle] do).
     */
    private fun googleAccount(token: String): Account {
        val source = PlayTokens(app, token)
        return Account(googleDriveStore(source, null), Provider.Google, source)
    }

    /** Google Drive, for setting up this phone from it ([findVaults], then [joined]). */
    suspend fun google(token: String): Account = withContext(dispatcher) { googleAccount(token) }

    /** After the person allowed Drive access: connects it, [onDone] gets an error or null. */
    fun connectGoogle(token: String, onDone: (String?) -> Unit) {
        worker.execute {
            val account = try {
                googleAccount(token)
            } catch (failed: Exception) {
                val message = describe(failed)
                handler.post { onDone(message) }
                return@execute
            }
            connectNow(account, onDone)
        }
    }

    /**
     * Signs in to iCloud in a browser tab (Apple's page; the session comes back to a one-shot
     * server on this phone). [onSignedIn] gets the account, [onError] a message; both on the
     * main thread, and neither after the returned function cancelled the sign-in.
     */
    fun signInApple(context: Context, onSignedIn: (Account) -> Unit, onError: (String) -> Unit): () -> Unit {
        val cancelled = AtomicBoolean(false)
        val running = AtomicReference<CloudKitSignIn?>(null)
        signer.execute {
            if (cancelled.get()) return@execute
            var account: Account? = null
            var error: String? = null
            try {
                CloudKitSignIn().use { signIn ->
                    running.set(signIn)
                    if (cancelled.get()) return@use
                    val page = signIn.page()
                    handler.post { if (!cancelled.get()) open(context, page) }
                    account = Account(signIn.finish(), Provider.ICloud)
                    running.set(null)
                }
            } catch (_: SyncException.Cancelled) {
            } catch (failed: SyncException.Failed) {
                error = app.getString(R.string.icloud_sign_in_failed, failed.detail)
            } catch (failed: Exception) {
                error = describe(failed)
            } finally {
                running.set(null)
            }
            handler.post {
                if (cancelled.get()) return@post
                val done = account
                if (done != null) onSignedIn(done) else onError(error ?: app.getString(R.string.icloud_sign_in_failed, "?"))
            }
        }
        return {
            cancelled.set(true)
            try {
                running.get()?.cancel()
            } catch (_: Exception) {
                // Already over.
            }
        }
    }

    private fun open(context: Context, url: String) {
        val intent = CustomTabsIntent.Builder().build()
        if (context !is Activity) intent.intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        intent.launchUrl(context, Uri.parse(url))
    }

    /**
     * After the person signed in to [account]'s provider: remembers it (and its session) and
     * syncs at once. Another provider this phone synced with is disconnected first: one at a time.
     */
    fun connect(account: Account, onDone: (String?) -> Unit) {
        worker.execute { connectNow(account, onDone) }
    }

    /** On [worker]. */
    private fun connectNow(account: Account, onDone: (String?) -> Unit) {
        val result = try {
            val engine = engine()
            val previous = _status.value.provider
            if (previous != null && previous != account.provider) {
                // Withdraws the other provider's access where it can.
                engine.disconnect()
                tokens?.forgetLast()
            }
            val email = account.store.account()
            Keys.clearSyncSession()
            account.store.session()?.let { Keys.saveSyncSession(account.provider.id, it) }
            engine.connect(account.store)
            tokens = account.tokens
            prefs().edit()
                .putString(PROVIDER, account.provider.id)
                .putString(ACCOUNT, email)
                .putString(STATE, Base64.encodeToString(engine.state(), Base64.NO_WRAP))
                .apply()
            // At once, so a round already queued behind this one uses the new provider.
            _status.value = Status(provider = account.provider, account = email)
            handler.post { now() }
            null
        } catch (failed: Exception) {
            describe(failed)
        }
        handler.post { onDone(result) }
    }

    fun disconnect() {
        handler.removeCallbacks(roundLater)
        _status.value = Status()
        forget()
        worker.execute {
            try {
                engine?.disconnect()
            } catch (_: Exception) {
            }
            tokens?.forgetLast()
            tokens = null
            // A round that ended meanwhile may have kept its state again.
            forget()
        }
    }

    /** Drops the connection: the provider, the account, the session and how far the rounds got. */
    private fun forget() {
        prefs().edit().remove(PROVIDER).remove(ACCOUNT).remove(STATE).apply()
        Keys.clearSyncSession()
    }

    /** A vault found in the account, for setting up this phone from it: its newest snapshot. */
    class Found(val snapshot: ByteArray, val devices: Int, val modified: String)

    /**
     * Every vault in the account, the most recently synced first. An account can hold more than
     * one (a vault made again after a reset): setting up tries each with the credentials given,
     * so the one they open is taken.
     */
    suspend fun findVaults(account: Account): List<Found> = withContext(dispatcher) {
        findVaultsIn(account.store).map { Found(it.snapshot, it.devices.toInt(), it.modified) }
    }

    /** After joining a vault found in [account]: keep syncing with it. */
    fun joined(account: Account) {
        connect(account) { }
    }

    // ---- Another vault in the account ----

    /** Debug builds: a made-up other vault, to see the choice without a provider. */
    fun demoConflict() {
        val modified = java.time.Instant.now().minusSeconds(3 * 3600).toString()
        _status.value = _status.value.copy(conflict = listOf(OtherVault("0123456789abcdef0123456789abcdef", 2, modified, 48_128, true)))
    }

    /**
     * Deletes this vault's copies from the account (every device's, the look and the picture),
     * then stops syncing here, as the next round would put this phone's copy back.
     */
    fun removeCloudCopy(onDone: (String?) -> Unit) {
        val provider = _status.value.provider ?: return
        handler.removeCallbacks(roundLater)
        worker.execute {
            val engine = engine()
            val error = try {
                resume(engine, provider)
                engine.removeCloudCopy()
                null
            } catch (failed: Exception) {
                describe(failed)
            }
            handler.post {
                if (error == null) disconnect() else now()
                onDone(error)
            }
        }
    }

    /** Keeps this vault: the other vaults' files leave the account, then sync goes on. */
    fun keepThisVault(onDone: (String?) -> Unit) {
        val others = _status.value.conflict.map { it.id }
        val provider = _status.value.provider ?: return
        worker.execute {
            val engine = engine()
            val error = try {
                resume(engine, provider)
                engine.keepThisVault(others)
                null
            } catch (failed: Exception) {
                describe(failed)
            } finally {
                persist(engine)
            }
            handler.post {
                if (error == null) {
                    _status.value = _status.value.copy(conflict = emptyList())
                    now()
                }
                onDone(error)
            }
        }
    }

    /**
     * Takes the newest other vault in this one's place: opens it with its master password and
     * Secret Key first, then removes this vault's files from the account and swaps the vaults.
     * [onDone] gets an error, or null once the other vault is open here.
     */
    fun useOtherVault(password: ByteArray, secretKey: String?, onDone: (String?) -> Unit) {
        val other = _status.value.conflict.firstOrNull()?.id ?: return
        val provider = _status.value.provider ?: return
        worker.execute {
            val engine = engine()
            val error = try {
                resume(engine, provider)
                // A two-secret vault needs its key; a password-only one opens with the password alone.
                if (secretKey != null) engine.useOtherVault(other, password, secretKey)
                else engine.useOtherVaultPasswordOnly(other, password)
                null
            } catch (failed: Exception) {
                describe(failed)
            } finally {
                password.fill(0)
                persist(engine)
            }
            handler.post {
                if (error != null) {
                    onDone(error)
                    return@post
                }
                try {
                    finishVaultReplacement()
                } catch (failed: Exception) {
                    onDone(describe(failed))
                    return@post
                }
                // The other vault opens from now on; the fingerprint was for this one.
                if (secretKey != null) Keys.saveSecretKey(secretKey) else Keys.clearSecretKey()
                Keys.clearBiometric()
                _status.value = _status.value.copy(conflict = emptyList())
                onDone(null)
                Session.refresh()
            }
        }
    }

    // ---- Words ----

    private fun label(provider: SyncProvider): String = app.getString(Provider.from(provider).label)

    /** What went wrong, for the person. */
    fun describe(error: Throwable): String = when (error) {
        is SyncException.NotConfigured -> app.getString(R.string.icloud_unavailable)
        is SyncException.SignedOut -> app.getString(Provider.from(error.provider).needsSignIn)
        is SyncException.Offline -> app.getString(R.string.cloud_offline, label(error.provider))
        is SyncException.Api -> app.getString(
            R.string.cloud_api_error,
            label(error.provider),
            if (error.detail.isEmpty()) "${error.status}" else "${error.status}: ${error.detail}",
        )
        is SyncException.Locked -> app.getString(R.string.cloud_locked)
        is SyncException.WrongCredentials -> app.getString(R.string.cloud_wrong_credentials)
        is SyncException.Gone -> app.getString(R.string.conflict_gone)
        is SyncException.Inconsistent -> app.getString(R.string.cloud_inconsistent, label(error.provider))
        is SyncException.NotConnected -> app.getString(R.string.cloud_sum_off)
        is SyncException.Cancelled -> app.getString(R.string.icloud_sign_in_failed, "—")
        is SyncException.TimedOut -> app.getString(R.string.icloud_sign_in_timeout)
        is SyncException.Failed -> error.detail
        else -> error.message ?: error.javaClass.simpleName
    }

    // ---- From before the engine ----

    /**
     * Once: the prefs the phone kept before the engine become its state, and a kept iCloud
     * token becomes a session; then the old keys go. A phone that synced goes on as it did.
     */
    private fun migrate() {
        val prefs = prefs()
        val hadSession = Keys.legacySyncSession()
        if (LEGACY.none { prefs.contains(it) } && hadSession == null) return
        if (prefs.getBoolean("drive_connected", false) && !prefs.contains(PROVIDER)) {
            val provider = Provider.of(prefs.getString("sync_provider", null)) ?: Provider.Google
            val legacy = LegacySyncPrefs(
                provider = provider.id,
                seen = prefs.getString("drive_seen", null),
                uploaded = prefs.getString("drive_uploaded", null),
                lastSync = if (prefs.contains("drive_last_sync")) prefs.getLong("drive_last_sync", 0) else null,
                lookSeen = prefs.getString("look_seen", null),
                lookRemote = prefs.getString("look_remote", null),
                lookRemoteChangedAt = if (prefs.contains("look_remote_changed_at")) prefs.getLong("look_remote_changed_at", -1) else null,
                lookRemoteSha = prefs.getString("look_remote_sha", null),
            )
            val state = try {
                migrateSyncState(legacy)
            } catch (_: Exception) {
                null
            }
            val edit = prefs.edit()
                .putString(PROVIDER, provider.id)
                .putString(ACCOUNT, prefs.getString("drive_email", null).orEmpty())
            if (state != null) edit.putString(STATE, Base64.encodeToString(state, Base64.NO_WRAP))
            edit.apply()
            if (provider == Provider.ICloud && hadSession?.first == Provider.ICloud.id) {
                try {
                    icloudSessionFromToken(hadSession.second)?.let { Keys.saveSyncSession(Provider.ICloud.id, it) }
                } catch (_: Exception) {
                }
            }
        }
        val cleanup = prefs.edit()
        LEGACY.forEach { cleanup.remove(it) }
        cleanup.apply()
        Keys.clearLegacySyncSession()
    }
}
