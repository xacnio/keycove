package dev.xacnio.keycove.sync

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Base64
import dev.xacnio.keycove.Keys
import dev.xacnio.keycove.Look
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONObject
import uniffi.keycove_mobile.deviceId
import uniffi.keycove_mobile.cancelVaultReplacement
import uniffi.keycove_mobile.exportBackup
import uniffi.keycove_mobile.finishVaultReplacement
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.stageVaultReplacement
import uniffi.keycove_mobile.mergeBackup
import uniffi.keycove_mobile.openShared
import uniffi.keycove_mobile.sealShared
import uniffi.keycove_mobile.syncFingerprint
import uniffi.keycove_mobile.vaultId
import java.util.concurrent.Executors

/**
 * Google Drive sync, the same files as the desktop: each device keeps its sealed snapshot as
 * `kc-<vault id>-<device id>.kcsnap` in the hidden app folder, and a round trip merges the other
 * devices' newer snapshots and uploads this one's when it changed. The look travels next to them
 * (`kc-<vault id>-look.kclook` and `-picture.kcpic`), newest change wins.
 *
 * Rounds run only while the vault is open (a snapshot needs the vault key): when it opens, a
 * few seconds after a change, every few minutes while open, and right before it locks.
 */
object CloudSync {
    data class Status(
        val connected: Boolean = false,
        val email: String = "",
        val busy: Boolean = false,
        val lastSync: Long = 0,
        val error: String? = null,
        /** Google wants the person to allow access again (from the settings). */
        val needsSignIn: Boolean = false,
        /** Other vaults in the account: rounds stop until the person picks which one stays. */
        val conflict: List<OtherVault> = emptyList(),
    )

    /** A different vault synced into the same account; the newest comes first in a list. */
    data class OtherVault(val id: String, val devices: Int, val modified: String)

    private const val SNAPSHOT = ".kcsnap"
    private const val LOOK = "look"
    private const val PICTURE = "picture"
    private const val SOON_MS = 4_000L
    private const val EVERY_MS = 3 * 60_000L

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private val roundLater = Runnable { start() }

    /** A round looked at the account since it was connected and found no other vault, so a
     *  copy may go up on its own (before the lock). */
    @Volatile private var checked = false

    private val _status = MutableStateFlow(Status())
    val status: StateFlow<Status> = _status

    private fun prefs() = Session.prefs()

    fun init(context: Context) {
        app = context.applicationContext
        _status.value = Status(
            connected = prefs().getBoolean("drive_connected", false),
            email = prefs().getString("drive_email", null).orEmpty(),
            lastSync = prefs().getLong("drive_last_sync", 0),
        )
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
        if (!connected || !isUnlocked() || _status.value.busy || _status.value.conflict.isNotEmpty()) return
        _status.value = _status.value.copy(busy = true)
        worker.execute {
            val error = try {
                round(null)
                null
            } catch (failed: NeedsSignIn) {
                _status.value = _status.value.copy(needsSignIn = true)
                app.getString(R.string.drive_needs_sign_in)
            } catch (failed: Exception) {
                failed.message ?: failed.javaClass.simpleName
            }
            handler.post {
                val now = System.currentTimeMillis()
                if (error == null) prefs().edit().putLong("drive_last_sync", now).apply()
                _status.value = _status.value.copy(
                    busy = false,
                    error = error,
                    lastSync = if (error == null) now else _status.value.lastSync,
                    needsSignIn = _status.value.needsSignIn && error != null,
                )
                handler.removeCallbacks(roundLater)
                if (isUnlocked()) handler.postDelayed(roundLater, EVERY_MS)
            }
        }
    }

    /** Uploads this phone's snapshot before the vault locks, if it changed since the last one. */
    fun beforeLock() {
        handler.removeCallbacks(roundLater)
        if (!connected || !isUnlocked() || !checked || _status.value.conflict.isNotEmpty()) return
        val snapshot = try {
            val fingerprint = Base64.encodeToString(syncFingerprint(), Base64.NO_WRAP)
            if (fingerprint == prefs().getString("drive_uploaded", null)) return
            Triple(exportBackup(), fingerprint, ownName())
        } catch (_: Exception) {
            return
        }
        worker.execute {
            try {
                val drive = Drive(GoogleAuth.token(app) ?: return@execute)
                val (bytes, fingerprint, name) = snapshot
                val existing = drive.list(name).firstOrNull { it.name == name }
                val file = drive.upload(name, existing?.id, bytes)
                remember(file)
                prefs().edit().putString("drive_uploaded", fingerprint).apply()
            } catch (_: Exception) {
                // The next round uploads it.
            }
        }
    }

    private class NeedsSignIn : Exception()

    private fun ownName() = "kc-${vaultId()}-${deviceId()}$SNAPSHOT"

    // ---- Connecting ----

    /** After the person allowed access: remembers the account and syncs at once. */
    fun connected(token: String, onDone: (String?) -> Unit) {
        worker.execute {
            val result = try {
                val email = Drive(token).email()
                prefs().edit()
                    .putBoolean("drive_connected", true)
                    .putString("drive_email", email)
                    .remove("drive_seen").remove("drive_uploaded")
                    .remove("look_seen").remove("look_remote_changed_at").remove("look_remote_sha")
                    .apply()
                checked = false
                handler.post {
                    _status.value = Status(connected = true, email = email)
                    now()
                }
                null
            } catch (failed: Exception) {
                failed.message ?: failed.javaClass.simpleName
            }
            handler.post { onDone(result) }
        }
    }

    fun disconnect() {
        handler.removeCallbacks(roundLater)
        checked = false
        prefs().edit()
            .remove("drive_connected").remove("drive_email").remove("drive_seen").remove("drive_uploaded")
            .remove("drive_last_sync").remove("look_seen").remove("look_remote_changed_at").remove("look_remote_sha")
            .apply()
        _status.value = Status()
        worker.execute {
            try {
                GoogleAuth.token(app)?.let {
                    Drive(it).revoke()
                    // Otherwise Play services hands this dead token out again on the next connect.
                    GoogleAuth.forget(app, it)
                }
            } catch (_: Exception) {
            }
        }
    }

    /** A vault found in the account, for setting up this phone from it: its newest snapshot. */
    class Found(val snapshot: ByteArray, val devices: Int, val modified: String)

    /**
     * Blocking: every vault in the account, the most recently synced first. An account can hold
     * more than one (a vault made again after a reset): setting up tries each with the
     * credentials given, so the one they open is taken.
     */
    fun findVaults(token: String): List<Found> {
        val drive = Drive(token)
        return drive.list("kc-").filter { it.name.endsWith(SNAPSHOT) }
            .mapNotNull { file -> vaultOf(file.name)?.let { it to file } }
            .groupBy({ it.first }, { it.second })
            .values
            .map { copies -> copies.maxBy { it.modified } to copies.size }
            .sortedByDescending { it.first.modified }
            .map { (newest, devices) ->
                if (dev.xacnio.keycove.BuildConfig.DEBUG) {
                    android.util.Log.d("Keycove", "drive vault ${vaultOf(newest.name)} devices=$devices modified=${newest.modified}")
                }
                Found(drive.download(newest.id), devices, newest.modified)
            }
    }

    /** After joining a vault found on Drive: keep syncing with it. */
    fun joined(token: String) {
        connected(token) { }
    }

    // ---- A round trip ----

    private fun seen(): MutableMap<String, String> {
        val json = runCatching { JSONObject(prefs().getString("drive_seen", "{}")!!) }.getOrDefault(JSONObject())
        return json.keys().asSequence().associateWith { json.getString(it) }.toMutableMap()
    }

    private fun remember(file: Drive.RemoteFile) {
        val seen = seen()
        seen[file.id] = file.modified
        prefs().edit().putString("drive_seen", JSONObject(seen as Map<*, *>).toString()).apply()
    }

    private fun round(retryToken: String?) {
        val token = retryToken ?: GoogleAuth.token(app) ?: throw NeedsSignIn()
        try {
            roundWith(Drive(token))
        } catch (failed: Drive.ApiError) {
            // An access token can die early; Play services hands out a new one.
            if (failed.status == 401 && retryToken == null) round(GoogleAuth.renewed(app, token) ?: throw NeedsSignIn()) else throw failed
        }
    }

    private fun roundWith(drive: Drive) {
        val vault = vaultId() ?: return
        val own = ownName()
        // The whole account, so another vault synced into it shows up.
        val everything = drive.list("kc-")
        val others = otherVaults(everything, vault)
        if (others.isNotEmpty()) {
            handler.post { _status.value = _status.value.copy(conflict = others) }
            return
        }
        checked = true
        val files = everything.filter { it.name.startsWith("kc-$vault-") }
        val seen = seen()

        // Theirs first, so ours carries the merge.
        var changed = false
        var failure: String? = null
        for (file in files) {
            if (!file.name.endsWith(SNAPSHOT) || file.name == own || seen[file.id] == file.modified) continue
            try {
                val report = mergeBackup(drive.download(file.id))
                if (report.added + report.updated + report.removed > 0u || report.passwordChanged) changed = true
                seen[file.id] = file.modified
            } catch (failed: Exception) {
                failure = failed.message
            }
        }
        prefs().edit().putString("drive_seen", JSONObject(seen as Map<*, *>).toString()).apply()
        if (changed) handler.post { Session.reload(quiet = true) }

        val fingerprint = Base64.encodeToString(syncFingerprint(), Base64.NO_WRAP)
        val existing = files.firstOrNull { it.name == own }
        if (existing == null || fingerprint != prefs().getString("drive_uploaded", null)) {
            val file = drive.upload(own, existing?.id, exportBackup())
            remember(file)
            prefs().edit().putString("drive_uploaded", fingerprint).apply()
        }

        if (Look.sync) syncLook(drive, vault, files)
        failure?.let { throw Exception(it) }
    }

    /** The vault id in a snapshot's name: `kc-<32 hex>-<device>.kcsnap`. */
    private fun vaultOf(name: String): String? {
        if (!name.startsWith("kc-") || !name.endsWith(SNAPSHOT)) return null
        val id = name.removePrefix("kc-").substringBefore('-')
        return id.takeIf { it.length == 32 && it.all { c -> c in '0'..'9' || c in 'a'..'f' } }
    }

    private fun otherVaults(files: List<Drive.RemoteFile>, vault: String): List<OtherVault> =
        files.mapNotNull { file -> vaultOf(file.name)?.takeIf { it != vault }?.let { it to file } }
            .groupBy({ it.first }, { it.second })
            .map { (id, copies) -> OtherVault(id, copies.size, copies.maxOf { it.modified }) }
            .sortedByDescending { it.modified }

    // ---- Another vault in the account ----

    /** Debug builds: a made-up other vault, to see the choice without Drive. */
    fun demoConflict() {
        val modified = java.time.Instant.now().minusSeconds(3 * 3600).toString()
        _status.value = _status.value.copy(conflict = listOf(OtherVault("0123456789abcdef0123456789abcdef", 2, modified)))
    }

    /** Keeps this vault: the other vaults' files leave Drive, then sync goes on. */
    fun keepThisVault(onDone: (String?) -> Unit) {
        val others = _status.value.conflict.map { it.id }
        worker.execute {
            val error = try {
                val drive = Drive(GoogleAuth.token(app) ?: throw NeedsSignIn())
                for (other in others) removeVault(drive, other)
                null
            } catch (failed: NeedsSignIn) {
                app.getString(R.string.drive_needs_sign_in)
            } catch (failed: Exception) {
                failed.message ?: failed.javaClass.simpleName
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
     * Secret Key first, then removes this vault's files from Drive and swaps the vaults.
     * [onDone] gets an error, or null once the other vault is open here.
     */
    fun useOtherVault(password: ByteArray, secretKey: String, onDone: (String?) -> Unit) {
        val other = _status.value.conflict.firstOrNull()?.id ?: return
        val own = vaultId() ?: return
        worker.execute {
            val error = try {
                val drive = Drive(GoogleAuth.token(app) ?: throw NeedsSignIn())
                val newest = drive.list("kc-$other-").filter { it.name.endsWith(SNAPSHOT) }.maxByOrNull { it.modified }
                    ?: throw Exception(app.getString(R.string.conflict_gone))
                stageVaultReplacement(drive.download(newest.id), password, secretKey)
                try {
                    removeVault(drive, own)
                } catch (failed: Exception) {
                    cancelVaultReplacement()
                    throw failed
                }
                null
            } catch (failed: NeedsSignIn) {
                app.getString(R.string.drive_needs_sign_in)
            } catch (failed: Exception) {
                failed.message ?: failed.javaClass.simpleName
            } finally {
                password.fill(0)
            }
            handler.post {
                if (error != null) {
                    onDone(error)
                    return@post
                }
                try {
                    finishVaultReplacement()
                } catch (failed: Exception) {
                    onDone(failed.message)
                    return@post
                }
                // The other vault's Secret Key opens it from now on; the fingerprint was for this one.
                Keys.saveSecretKey(secretKey)
                Keys.clearBiometric()
                prefs().edit()
                    .remove("drive_seen").remove("drive_uploaded")
                    .remove("look_seen").remove("look_remote_changed_at").remove("look_remote_sha")
                    .apply()
                checked = false
                _status.value = _status.value.copy(conflict = emptyList())
                onDone(null)
                Session.refresh()
            }
        }
    }

    private fun removeVault(drive: Drive, vault: String) {
        for (file in drive.list("kc-$vault-")) drive.delete(file.id)
    }

    private fun syncLook(drive: Drive, vault: String, files: List<Drive.RemoteFile>) {
        val lookName = "kc-$vault-look.kclook"
        val pictureName = "kc-$vault-picture.kcpic"
        val lookFile = files.firstOrNull { it.name == lookName }
        val pictureFile = files.firstOrNull { it.name == pictureName }
        val prefs = prefs()

        if (lookFile != null && lookFile.modified != prefs.getString("look_seen", null)) {
            val remote = Look.parse(openShared(LOOK, drive.download(lookFile.id)))
            if (remote != null) {
                prefs.edit()
                    .putString("look_seen", lookFile.modified)
                    .putLong("look_remote_changed_at", remote.changedAt)
                    .putString("look_remote_sha", remote.pictureSha)
                    .putString("look_remote", String(Look.toRemoteJson(remote)))
                    .apply()
            }
        }
        val remoteChangedAt = if (lookFile == null) -1L else prefs.getLong("look_remote_changed_at", -1L)
        val local = Look.choice

        if (lookFile != null && remoteChangedAt > local.changedAt) {
            val remote = prefs.getString("look_remote", null)?.let { Look.parse(it.toByteArray()) } ?: return
            if (!Look.hasPicture(remote)) {
                val custom = Look.wallpaperOf(remote.wallpaper) as? Look.Wallpaper.Custom
                val bytes = pictureFile?.let { openShared(PICTURE, drive.download(it.id)) }
                if (custom == null || bytes == null) return
                if (remote.pictureSha != null && Look.sha256(bytes) != remote.pictureSha) return
                if (!Look.savePicture(custom.name, bytes)) return
            }
            handler.post { Look.adopt(remote) }
            return
        }

        if (lookFile == null || local.changedAt > remoteChangedAt) {
            val sha = Look.pictureSha()
            if (sha != null && sha != prefs.getString("look_remote_sha", null)) {
                val custom = Look.wallpaper as Look.Wallpaper.Custom
                val bytes = Look.pictureFile(custom.name)!!.readBytes()
                drive.upload(pictureName, pictureFile?.id, sealShared(PICTURE, bytes))
            }
            val uploaded = drive.upload(lookName, lookFile?.id, sealShared(LOOK, Look.toJson()))
            prefs.edit()
                .putString("look_seen", uploaded.modified)
                .putLong("look_remote_changed_at", local.changedAt)
                .putString("look_remote_sha", sha)
                .apply()
        }
    }
}
