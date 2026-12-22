// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.sync

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.widget.Toast
import androidx.browser.customtabs.CustomTabsIntent
import dev.xacnio.keycove.Biometric
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.Problems
import dev.xacnio.keycove.Profiles
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import dev.xacnio.keycove.ui.item.GeneratorChoices
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import uniffi.keycove_mobile.CloudKitSignIn
import uniffi.keycove_mobile.icloudAccountPin
import uniffi.keycove_mobile.LegacySyncPrefs
import uniffi.keycove_mobile.LookHost
import uniffi.keycove_mobile.PendingUpload
import uniffi.keycove_mobile.RemoteStore
import uniffi.keycove_mobile.SyncEngine
import uniffi.keycove_mobile.SyncException
import uniffi.keycove_mobile.SyncLook
import uniffi.keycove_mobile.SyncProgressView
import uniffi.keycove_mobile.SyncRoundReport
import uniffi.keycove_mobile.finishVaultReplacement
import uniffi.keycove_mobile.googleDriveStore
import uniffi.keycove_mobile.icloudConfigured
import uniffi.keycove_mobile.icloudSessionFromToken
import uniffi.keycove_mobile.icloudStore
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.migrateSyncState
import uniffi.keycove_mobile.syncErrorText
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import uniffi.keycove_mobile.findVaults as findVaultsIn
import uniffi.keycove_mobile.syncTiming

/**
 * Schedules rounds of the shared Rust `SyncEngine` and keeps its state and session.
 * Rounds need the vault key, so they run only while unlocked. Every engine and store call blocks
 * (the store calls back into [PlayTokens] and [LookBridge]) and runs on [worker].
 */
object CloudSync {
    data class Status(
        val provider: Provider? = null,
        /** Known for Google only. */
        val account: String = "",
        val busy: Boolean = false,
        val lastSync: Long = 0,
        val error: String? = null,
        val needsSignIn: Boolean = false,
        /** Rounds stop until the user picks which vault stays. */
        val conflict: List<OtherVault> = emptyList(),
    ) {
        val connected: Boolean get() = provider != null
    }

    /** Newest first in a list. */
    data class OtherVault(
        val id: String,
        val devices: Int,
        val modified: String,
        /** Newest encrypted snapshot size in bytes. */
        val size: Long = 0,
        /** False for a password-only vault. */
        val needsSecretKey: Boolean = true,
    )

    private val timing by lazy { syncTiming() }

    /** Debounce so a burst of edits goes up together. */
    private val SOON_MS: Long get() = timing.settleSeconds.toLong() * 1000
    /** How long the lock waits for the snapshot to be prepared (not sent). */
    private const val FLUSH_WAIT_MS = 1_500L
    private const val PROGRESS_EVERY_MS = 250L
    private const val RIVAL_CHECK_MS = 2_000L

    // Prefs. Engine state is not secret (file ids, times); the session is sealed by Keys.
    private const val PROVIDER = "cloud_provider"
    private const val ACCOUNT = "cloud_account"
    private const val STATE = "cloud_state"
    /** `keycove_sync::account_pin` of the account last synced with; kept past an expired session. */
    private const val ACCOUNT_PIN = "cloud_account_pin"
    /** There while the pin comes from the last sign-in alone; a pin a later sign-in matched is the user's. */
    private const val ACCOUNT_PIN_NEW = "cloud_account_pin_new"

    /** Pre-engine keys, migrated once then removed. */
    private val LEGACY = listOf(
        "drive_connected", "sync_provider", "drive_email", "drive_seen", "drive_uploaded", "drive_last_sync",
        "look_seen", "look_remote", "look_remote_changed_at", "look_remote_sha",
    )

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())

    private val worker = Executors.newSingleThreadExecutor { work -> Thread(work, "keycove-sync").apply { isDaemon = true } }
    private val dispatcher = worker.asCoroutineDispatcher()

    /** Apple's browser sign-in waits up to five minutes here, off the round thread. */
    private val signer = Executors.newSingleThreadExecutor { work -> Thread(work, "keycove-icloud-sign-in").apply { isDaemon = true } }

    private val roundLater = Runnable { start() }

    // Only touched on [worker].
    private var engine: SyncEngine? = null
    private var tokens: PlayTokens? = null

    private val _status = MutableStateFlow(Status())
    val status: StateFlow<Status> = _status

    /** Null when nothing is moving. Polled about four times a second while a round runs. */
    private val _progress = MutableStateFlow<SyncProgressView?>(null)
    val progress: StateFlow<SyncProgressView?> = _progress

    /** Off [worker], which the round keeps busy. */
    private val poller = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /** Only when the build carries the CloudKit API token. */
    val icloudAvailable: Boolean by lazy { runCatching { icloudConfigured() }.getOrDefault(false) }

    /** Per profile: each vault has its own provider and account. */
    private fun prefs() = Profiles.vaultPrefs()

    fun init(context: Context) {
        app = context.applicationContext
        migrate()
        load()
    }

    private fun load() {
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

    /** Waits for queued sync work (the last upload) so a profile switch never mixes two vaults. */
    fun afterPending(action: () -> Unit) {
        worker.execute { handler.post(action) }
    }

    fun profileChanged() {
        handler.removeCallbacks(roundLater)
        worker.execute {
            engine = null
            tokens = null
        }
        _status.value = Status()
        migrate()
        load()
    }

    /** Coalesced with other requests. */
    fun soon() {
        if (!connected || dev.xacnio.keycove.StoreDemo.active) return
        handler.removeCallbacks(roundLater)
        handler.postDelayed(roundLater, SOON_MS)
    }

    fun now() {
        handler.removeCallbacks(roundLater)
        start()
    }

    private fun start() {
        val provider = _status.value.provider ?: return
        if (!isUnlocked() || _status.value.busy || _status.value.conflict.isNotEmpty()) return
        _status.value = _status.value.copy(busy = true)
        worker.execute {
            // Post-round decisions come from `keycove_sync::RoundReport`, the same on every platform.
            var failure: String? = null
            val report: SyncRoundReport? = try {
                val engine = engine()
                resume(engine, provider)
                label(engine)
                watching(engine) { engine.roundReport(Profiles.siblings()) }
            } catch (failed: Exception) {
                failure = errorText(failed)
                null
            }
            var last: Long? = null
            // The report's delay (none while the user must act), else the retry wait.
            var nextIn: Long? = timing.retrySeconds.toLong()
            engine?.let {
                persist(it)
                last = report?.lastSync ?: it.lastSync()
            }
            if (report != null) {
                nextIn = if (report.runAgainNow) 0L else report.nextIn?.toLong()
                // Play services keeps handing out a dead token; iCloud's store survives, so re-sign-in resumes.
                if (report.forgetSession && provider == Provider.Google) tokens?.forgetLast()
                // Unsure which of two accounts was the user's.
                if (report.forgetAccount && prefs().getBoolean(ACCOUNT_PIN_NEW, false)) {
                    prefs().edit().remove(ACCOUNT_PIN).remove(ACCOUNT_PIN_NEW).apply()
                }
            }
            val error = if (report == null) failure else report.error
            handler.post {
                if (_status.value.provider != provider) return@post
                if (report != null && report.reload) Session.reload(quiet = true)
                // Another device's generator history, templates or never-save list came in.
                if (report != null && report.prefsChanged) {
                    GeneratorChoices.changed()
                    // Favorites and tag orders are settings too.
                    if (!report.reload) Session.reload(quiet = true)
                }
                // e.g. "Your master password changed on another device…": once, not as an error.
                report?.notice?.let { Toast.makeText(app, it, Toast.LENGTH_LONG).show() }
                _status.value = _status.value.copy(
                    busy = false,
                    error = error,
                    lastSync = last ?: _status.value.lastSync,
                    needsSignIn = report?.needsSignIn ?: false,
                    conflict = report?.conflict
                        ?.map { OtherVault(it.vaultId, it.devices.toInt(), it.modified, it.size.toLong(), it.needsSecretKey) }
                        ?: _status.value.conflict,
                )
                handler.removeCallbacks(roundLater)
                nextIn?.let { seconds -> if (isUnlocked()) handler.postDelayed(roundLater, seconds * 1000) }
            }
        }
    }

    /** Prepares the snapshot while the vault is still open; sends it after the lock. */
    fun beforeLock() {
        handler.removeCallbacks(roundLater)
        if (!connected || !isUnlocked() || _status.value.busy || _status.value.conflict.isNotEmpty()) return
        val prepared: Future<PendingUpload?> = worker.submit(Callable { engine?.prepareFlush() })
        val pending: PendingUpload? = try {
            prepared.get(FLUSH_WAIT_MS, TimeUnit.MILLISECONDS)
        } catch (_: Exception) {
            // Busy or failed: the next round uploads it.
            prepared.cancel(false)
            return
        }
        if (pending == null) return
        worker.execute {
            val running = engine
            try {
                if (running != null) watching(running) { pending.send() } else pending.send()
            } catch (_: Exception) {
                // The next round uploads it.
            } finally {
                pending.close()
                engine?.let { persist(it) }
            }
        }
    }

    /** The engine's progress never waits on the round, so it is polled from another thread. */
    private fun <T> watching(engine: SyncEngine, work: () -> T): T {
        val reading = poller.launch {
            while (isActive) {
                delay(PROGRESS_EVERY_MS)
                _progress.value = try {
                    engine.progress()
                } catch (_: Exception) {
                    null
                }
            }
        }
        try {
            return work()
        } finally {
            // Wait for an in-flight read so none lands after the clear.
            runBlocking { reading.cancelAndJoin() }
            _progress.value = null
        }
    }

    private object LookBridge : LookHost {
        override fun current(): SyncLook? {
            if (!Look.sync) return null
            return Look.syncLook()
        }

        override fun picture(name: String): ByteArray? =
            try {
                Look.pictureFile(name)?.takeIf { it.isFile }?.readBytes()
            } catch (_: Exception) {
                null
            }

        override fun savePicture(name: String, bytes: ByteArray): Boolean = Look.savePicture(name, bytes)

        override fun adopt(look: SyncLook, pictureReady: Boolean) {
            val seen = Look.choice.changedAt
            // Skip if changed locally meanwhile: the next round decides again.
            handler.post { if (Look.choice.changedAt == seen) Look.adopt(look, pictureReady) }
        }

        override fun markChanged(changedAt: Long) {
            handler.post { if (Look.choice.changedAt == 0L) Look.markChanged(changedAt) }
        }
    }

    /** Profile name and colour, shown masked when another device joins and picks a vault. */
    private fun label(engine: SyncEngine) {
        val profile = Profiles.active.value
        engine.setProfileLabel(profile?.name, profile?.color)
    }

    private fun engine(): SyncEngine = engine ?: SyncEngine(keptState(), LookBridge).also { engine = it }

    private fun keptState(): ByteArray? =
        prefs().getString(STATE, null)?.let { runCatching { Base64.decode(it, Base64.NO_WRAP) }.getOrNull() }

    /** Leaves the engine unconnected when it can't. */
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
        if (store != null) {
            engine.resume(store)
            engine.keepAlongside(Profiles.siblings())
        } else {
            // No session: the round report asks to sign in again.
            engine.signedOutOf(provider.sync)
        }
    }

    /** Unless sync was turned off meanwhile. */
    private fun persist(engine: SyncEngine) {
        val provider = _status.value.provider ?: return
        try {
            prefs().edit().putString(STATE, Base64.encodeToString(engine.state(), Base64.NO_WRAP)).apply()
            engine.takeSession()?.let { Keys.saveSyncSession(provider.id, it) }
        } catch (_: Exception) {
        }
    }

    /** Blocking. Also fetches the account's address. */
    private fun googleAccount(token: String): Account {
        val source = PlayTokens(app, token)
        return Account(googleDriveStore(source, null), Provider.Google, source)
    }

    /** For setting up this phone from Drive ([findVaults], then [joined]). */
    suspend fun google(token: String): Account = withContext(dispatcher) { googleAccount(token) }

    /** [onDone] gets an error or null. */
    fun connectGoogle(token: String, onDone: (String?) -> Unit) {
        worker.execute {
            val account = try {
                googleAccount(token)
            } catch (failed: Exception) {
                val message = errorText(failed)
                handler.post { onDone(message) }
                return@execute
            }
            connectNow(account, onDone)
        }
    }

    /**
     * Apple's page in a browser tab; the session returns through [ICloudReturnActivity].
     * Callbacks run on main, never after cancel.
     */
    fun signInApple(context: Context, onSignedIn: (Account) -> Unit, onError: (String) -> Unit): () -> Unit {
        val rival = rivalForICloudLink()
        if (rival != null) {
            handler.post { onError(app.getString(R.string.icloud_link_claimed, rival)) }
            return {}
        }
        val cancelled = AtomicBoolean(false)
        val running = AtomicReference<CloudKitSignIn?>(null)
        signer.execute {
            if (cancelled.get()) return@execute
            var account: Account? = null
            var error: String? = null
            // One that turns the link on only once the page is open.
            var late: String? = null
            val watch = poller.launch(start = CoroutineStart.LAZY) {
                while (isActive) {
                    delay(RIVAL_CHECK_MS)
                    val found = rivalForICloudLink() ?: continue
                    late = found
                    runCatching { running.get()?.cancel() }
                    break
                }
            }
            try {
                CloudKitSignIn().use { signIn ->
                    running.set(signIn)
                    watch.start()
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
                error = errorText(failed)
            } finally {
                running.set(null)
                runBlocking { watch.cancelAndJoin() }
            }
            (late ?: rivalForICloudLink())?.let {
                account = null
                error = app.getString(R.string.icloud_link_claimed, it)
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

    /** Another app that could be handed Apple's sign-in link instead of Keycove, by name. */
    private fun rivalForICloudLink(): String? {
        val packages = app.packageManager
        // Switched-off ones too: they can turn themselves on while the page is open.
        val flags = PackageManager.MATCH_ALL or PackageManager.MATCH_DISABLED_COMPONENTS
        // Plain, and shaped like Apple's real answer: a filter may match only one of them.
        val handlers = listOf("", "?ckWebAuthToken=x", "?ckSession=x&ckWebAuthToken=x").flatMap { query ->
            val link = Intent(Intent.ACTION_VIEW, Uri.parse("cloudkit-icloud.dev.xacnio.keycove://cloudkit/$query"))
                .addCategory(Intent.CATEGORY_BROWSABLE)
            if (Build.VERSION.SDK_INT >= 33) {
                packages.queryIntentActivities(link, PackageManager.ResolveInfoFlags.of(flags.toLong()))
            } else {
                @Suppress("DEPRECATION")
                packages.queryIntentActivities(link, flags)
            }
        }
        val rival = handlers.map { it.activityInfo.applicationInfo }.firstOrNull { it.packageName != app.packageName } ?: return null
        return packages.getApplicationLabel(rival).toString().ifBlank { rival.packageName }
    }

    private fun open(context: Context, url: String) {
        val intent = CustomTabsIntent.Builder().build()
        if (context !is Activity) intent.intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        intent.launchUrl(context, Uri.parse(url))
    }

    enum class AccountDoubt {
        /** Not the account this vault last synced with. */
        Other,
        /** Nothing to compare with, and Apple's answer comes as a link anyone could have sent. */
        First,
    }

    /** What to ask before [account] gets the vault; null when nothing. */
    fun doubtAbout(account: Account): AccountDoubt? {
        if (account.provider != Provider.ICloud) return null
        val kept = prefs().getString(ACCOUNT_PIN, null)
        val now = pinOf(account)
        if (kept == null || now == null) return AccountDoubt.First
        return if (kept == now) null else AccountDoubt.Other
    }

    private fun pinOf(account: Account): String? =
        if (account.provider == Provider.ICloud) account.store.session()?.let { icloudAccountPin(it) } else null

    /** One provider at a time: any other is disconnected first. Syncs at once. */
    fun connect(account: Account, onDone: (String?) -> Unit) {
        worker.execute { connectNow(account, onDone) }
    }

    private fun connectNow(account: Account, onDone: (String?) -> Unit) {
        val result = try {
            val engine = engine()
            val previous = _status.value.provider
            if (previous != null && previous != account.provider) {
                // Revokes the other provider's access where possible.
                engine.disconnect()
                tokens?.forgetLast()
            }
            val email = account.store.account()
            Keys.clearSyncSession()
            account.store.session()?.let { Keys.saveSyncSession(account.provider.id, it) }
            engine.connect(account.store)
            // Fresh state: re-add the other profiles' vaults.
            engine.keepAlongside(Profiles.siblings())
            tokens = account.tokens
            val pin = pinOf(account)
            val known = pin != null && prefs().getString(ACCOUNT_PIN, null) == pin
            prefs().edit()
                .putString(PROVIDER, account.provider.id)
                .putString(ACCOUNT, email)
                .putString(STATE, Base64.encodeToString(engine.state(), Base64.NO_WRAP))
                .apply {
                    if (pin != null) putString(ACCOUNT_PIN, pin) else remove(ACCOUNT_PIN)
                    if (pin != null && !known) putBoolean(ACCOUNT_PIN_NEW, true) else remove(ACCOUNT_PIN_NEW)
                }
                .apply()
            // At once, so a round already queued uses the new provider.
            _status.value = Status(provider = account.provider, account = email)
            handler.post { now() }
            null
        } catch (failed: Exception) {
            errorText(failed)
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
            // A round that ended meanwhile may have saved its state again.
            forget()
        }
    }

    private fun forget() {
        prefs().edit().remove(PROVIDER).remove(ACCOUNT).remove(STATE).remove(ACCOUNT_PIN).remove(ACCOUNT_PIN_NEW).apply()
        Keys.clearSyncSession()
    }

    /** Its newest snapshot. */
    class Found(
        val snapshot: ByteArray,
        val devices: Int,
        val modified: String,
        val vaultId: String = "",
        /** Already masked ("K•••••l"); null when no device wrote a label. */
        val label: String? = null,
        /** 0xRRGGBB. */
        val color: UInt? = null,
        /** False for a password-only vault. */
        val needsSecretKey: Boolean = true,
    )

    /** Newest first. An account may hold several (recreated after a reset); setup tries each. */
    suspend fun findVaults(account: Account): List<Found> = withContext(dispatcher) {
        // Vaults another profile here already keeps are not offered.
        val taken = Profiles.siblings().map { it.lowercase() }.toSet()
        findVaultsIn(account.store).filter { it.vaultId.lowercase() !in taken }.map {
            Found(it.snapshot, it.devices.toInt(), it.modified, it.vaultId, it.label, it.color, it.needsSecretKey)
        }
    }

    fun joined(account: Account) {
        connect(account) { }
    }

    fun demoConflict() {
        val modified = java.time.Instant.now().minusSeconds(3 * 3600).toString()
        _status.value = _status.value.copy(conflict = listOf(OtherVault("0123456789abcdef0123456789abcdef", 2, modified, 48_128, true)))
    }

    /** Deletes every device's copies, look and picture, then stops syncing so nothing re-uploads. */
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
                errorText(failed)
            }
            handler.post {
                if (error == null) disconnect() else now()
                onDone(error)
            }
        }
    }

    /** Deletes the other vaults' files, then sync continues. */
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
                errorText(failed)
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

    /** The other vaults (other profiles, here or elsewhere) stay alongside. */
    fun keepBoth(onDone: (String?) -> Unit) {
        val others = _status.value.conflict.map { it.id }
        val provider = _status.value.provider ?: return
        worker.execute {
            val engine = engine()
            val error = try {
                resume(engine, provider)
                engine.keepAlongside(others)
                null
            } catch (failed: Exception) {
                errorText(failed)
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

    /** Opens the other vault first, then deletes this one's files and swaps. */
    fun useOtherVault(password: ByteArray, secretKey: String?, onDone: (String?) -> Unit) {
        val other = _status.value.conflict.firstOrNull()?.id ?: return
        val provider = _status.value.provider ?: return
        worker.execute {
            val engine = engine()
            val error = try {
                resume(engine, provider)
                // Password-only vaults open without a Secret Key.
                if (secretKey != null) engine.useOtherVault(other, password, secretKey)
                else engine.useOtherVaultPasswordOnly(other, password)
                null
            } catch (failed: Exception) {
                errorText(failed)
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
                    onDone(errorText(failed))
                    return@post
                }
                // The fingerprint seal was for the old vault.
                if (secretKey != null) Keys.saveSecretKey(secretKey) else Keys.clearSecretKey()
                Keys.clearBiometric()
                Biometric.passwordGiven(app, fresh = true)
                _status.value = _status.value.copy(conflict = emptyList())
                onDone(null)
                Session.refresh()
            }
        }
    }

    /** Empty when cancelled. */
    fun errorText(error: Throwable): String = when (error) {
        is SyncException -> syncErrorText(error)
        else -> {
            Problems.note("sync", "failed", error)
            error.message ?: error.javaClass.simpleName
        }
    }

    /** One-time migration of pre-engine prefs and the iCloud token into engine state. */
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
