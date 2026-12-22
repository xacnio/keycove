// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.update

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageInstaller
import android.os.Build
import android.util.Log
import androidx.annotation.StringRes
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import dev.xacnio.keycove.BuildConfig
import dev.xacnio.keycove.Problems
import dev.xacnio.keycove.R
import dev.xacnio.keycove.Session
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.coroutines.coroutineContext

/**
 * Self-update from GitHub Releases, for the `github` flavor only ([BuildConfig.SELF_UPDATE]); Play
 * builds, and GitHub builds that Play installed, leave updating to Play. The release workflow publishes
 * [MANIFEST]; a newer `versionCode` there is offered, downloaded to the cache, checked against its size
 * and SHA-256, and installed with a [PackageInstaller] session ([UpdateReceiver] gets the result).
 */
object Updates {
    const val MANIFEST = "https://keycove.xacnio.dev/updates/android.json"
    private const val PLAY = "com.android.vending"
    private const val PREFS = "keycove_updates"
    private const val AUTO = "auto"
    private const val LAST_CHECK = "last_check"
    /** As on the desktop. */
    private const val MAX_MANIFEST = 256 * 1024
    private const val SKIPPED = "skipped"
    // Set while Android's "install unknown apps" screen is open: changing it can restart the app.
    private const val RESUME = "resume"
    private const val DAY = 24 * 60 * 60 * 1000L
    private const val TAG = "KeycoveUpdate"

    data class Release(
        val version: String,
        val code: Long,
        val notes: String,
        val page: String,
        val apk: String,
        val sha256: String,
        val size: Long,
    )

    sealed interface Step {
        data object Offered : Step
        data object Permission : Step
        data class Downloading(val percent: Int) : Step
        data object Installing : Step
        data class Failed(@StringRes val message: Int) : Step
    }

    enum class Check { Available, UpToDate, Failed }

    private val _release = MutableStateFlow<Release?>(null)
    /** The update offered; the dialog shows while it's set. */
    val release: StateFlow<Release?> = _release.asStateFlow()
    private val _step = MutableStateFlow<Step>(Step.Offered)
    val step: StateFlow<Step> = _step.asStateFlow()
    private val _checking = MutableStateFlow(false)
    val checking: StateFlow<Boolean> = _checking.asStateFlow()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var work: Job? = null

    /** The installer's confirmation, kept until Keycove is in front again (a background app can't open it). */
    @Volatile
    private var confirmation: Intent? = null

    /** False in Play builds and when Play installed this one. */
    fun available(context: Context): Boolean = BuildConfig.SELF_UPDATE && installer(context) != PLAY

    private fun installer(context: Context): String? = runCatching {
        val pm = context.packageManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            pm.getInstallSourceInfo(context.packageName).installingPackageName
        } else {
            @Suppress("DEPRECATION")
            pm.getInstallerPackageName(context.packageName)
        }
    }.getOrNull()

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun auto(context: Context): Boolean = prefs(context).getBoolean(AUTO, true)

    fun setAuto(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(AUTO, on).apply()
    }

    /** 0 before the first check. */
    fun lastCheck(context: Context): Long = prefs(context).getLong(LAST_CHECK, 0L)

    fun canInstall(context: Context): Boolean = context.packageManager.canRequestPackageInstalls()

    /** At app start: at most once a day while automatic checks are on, or right away to finish an update the permission screen interrupted. */
    fun checkOnStart(context: Context) {
        if (!available(context)) return
        val app = context.applicationContext
        val prefs = prefs(app)
        val resume = prefs.getBoolean(RESUME, false)
        val since = System.currentTimeMillis() - prefs.getLong(LAST_CHECK, 0L)
        // A clock set back counts as due.
        if (!resume && (!auto(app) || since in 0 until DAY)) return
        prefs.edit().remove(RESUME).apply()
        scope.launch {
            if (runCheck(app, manual = resume) == Check.Available && resume && canInstall(app)) start(app)
        }
    }

    /** From "Check for updates": offers even a skipped version. */
    suspend fun check(context: Context): Check = runCheck(context.applicationContext, manual = true)

    private suspend fun runCheck(context: Context, manual: Boolean): Check = withContext(Dispatchers.IO) {
        if (!available(context)) return@withContext Check.UpToDate
        _checking.value = true
        try {
            // No manifest yet (404) is no update; a network error tries again next time.
            val found = try {
                fetch()
            } catch (e: Exception) {
                Problems.note("update", "check", e)
                return@withContext Check.Failed
            }
            val prefs = prefs(context)
            prefs.edit().putLong(LAST_CHECK, System.currentTimeMillis()).apply()
            if (found == null || found.code <= BuildConfig.VERSION_CODE) return@withContext Check.UpToDate
            if (!manual && found.code == prefs.getLong(SKIPPED, 0L)) return@withContext Check.UpToDate
            // Don't disturb an update already under way.
            if (work?.isActive != true && _step.value != Step.Installing) {
                _step.value = Step.Offered
                _release.value = found
            }
            Check.Available
        } finally {
            _checking.value = false
        }
    }

    private fun fetch(): Release? {
        val connection = open(MANIFEST)
        try {
            connection.setRequestProperty("Accept", "application/json")
            val code = connection.responseCode
            if (code == HttpURLConnection.HTTP_NOT_FOUND) return null
            if (code !in 200..299) throw IOException("HTTP $code")
            val bytes = connection.inputStream.use { input ->
                val kept = java.io.ByteArrayOutputStream()
                val buffer = ByteArray(8192)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    if (kept.size() + read > MAX_MANIFEST) throw java.io.IOException("update manifest is too large")
                    kept.write(buffer, 0, read)
                }
                kept.toByteArray()
            }
            return parse(String(bytes, Charsets.UTF_8))
        } finally {
            connection.disconnect()
        }
    }

    private fun parse(text: String): Release {
        val json = JSONObject(text)
        // One apk per ABI: the first this device runs, in its order of preference.
        val apks = json.getJSONObject("apks")
        val abi = Build.SUPPORTED_ABIS.firstOrNull { apks.has(it) }
            ?: throw IOException("no apk for ${Build.SUPPORTED_ABIS.joinToString()}")
        val apk = apks.getJSONObject(abi)
        val release = Release(
            version = json.getString("version"),
            code = json.getLong("versionCode"),
            notes = json.optString("notes"),
            page = json.optString("url"),
            apk = apk.getString("url"),
            sha256 = apk.getString("sha256").lowercase(),
            size = apk.getLong("size"),
        )
        require(release.apk.startsWith("https://")) { "apk url is not https" }
        require(release.sha256.matches(Regex("[0-9a-f]{64}"))) { "bad sha256" }
        require(release.size > 0) { "bad size" }
        return release
    }

    private fun open(url: String): HttpURLConnection = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 15_000
        readTimeout = 30_000
        useCaches = false
        // GitHub's download links redirect to its storage, https to https.
        instanceFollowRedirects = true
        setRequestProperty("User-Agent", "Keycove-Android/${BuildConfig.VERSION_NAME}")
    }

    /** "Later": asks again at the next daily check. */
    fun later() {
        if (work?.isActive == true) return
        _release.value = null
    }

    fun skip(context: Context) {
        val release = _release.value ?: return
        prefs(context).edit().putLong(SKIPPED, release.code).apply()
        later()
    }

    /** "Update": asks for the install permission first if Android needs it. */
    fun update(context: Context) {
        if (canInstall(context)) start(context) else _step.value = Step.Permission
    }

    /** Before opening the permission screen; [permissionAnswered] clears it. */
    fun awaitPermission(context: Context) {
        prefs(context).edit().putBoolean(RESUME, true).apply()
        Session.awaitingResult = true
    }

    fun permissionAnswered(context: Context) {
        prefs(context).edit().remove(RESUME).apply()
        if (canInstall(context) && _release.value != null) start(context)
    }

    fun cancel() {
        work?.cancel()
        work = null
        _step.value = Step.Offered
    }

    private fun start(context: Context) {
        val release = _release.value ?: return
        if (work?.isActive == true) return
        val app = context.applicationContext
        _step.value = Step.Downloading(0)
        work = scope.launch {
            val file = try {
                download(app, release)
            } catch (e: Mismatch) {
                Problems.note("update", "rejected", e)
                fail(R.string.update_failed_verify)
                return@launch
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                Problems.note("update", "download", e)
                fail(R.string.update_failed_download)
                return@launch
            }
            _step.value = Step.Installing
            try {
                install(app, file)
            } catch (e: Exception) {
                Problems.note("update", "install", e)
                fail(R.string.update_failed_install)
            } finally {
                // The session holds its own copy once committed.
                file.delete()
            }
        }
    }

    private fun fail(@StringRes message: Int) {
        _step.value = Step.Failed(message)
    }

    private class Mismatch(message: String) : IOException(message)

    private suspend fun download(context: Context, release: Release): File {
        val dir = File(context.cacheDir, "updates")
        dir.deleteRecursively()
        dir.mkdirs()
        val file = File(dir, "Keycove-${release.code}.apk")
        val digest = MessageDigest.getInstance("SHA-256")
        val connection = open(release.apk)
        try {
            val code = connection.responseCode
            if (code !in 200..299) throw IOException("HTTP $code")
            var read = 0L
            connection.inputStream.use { input ->
                file.outputStream().use { output ->
                    val buffer = ByteArray(1 shl 16)
                    while (true) {
                        coroutineContext.ensureActive()
                        val n = input.read(buffer)
                        if (n < 0) break
                        read += n
                        if (read > release.size) throw Mismatch("larger than ${release.size} bytes")
                        digest.update(buffer, 0, n)
                        output.write(buffer, 0, n)
                        val percent = (read * 100 / release.size).toInt()
                        if ((_step.value as? Step.Downloading)?.percent != percent) _step.value = Step.Downloading(percent)
                    }
                }
            }
            if (read != release.size) throw Mismatch("$read of ${release.size} bytes")
            val sha256 = digest.digest().joinToString("") { "%02x".format(it) }
            if (sha256 != release.sha256) throw Mismatch("sha256 $sha256")
            return file
        } catch (e: Throwable) {
            file.delete()
            throw e
        } finally {
            connection.disconnect()
        }
    }

    @SuppressLint("MissingPermission")
    private fun install(context: Context, apk: File) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(apk.length())
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                setPackageSource(PackageInstaller.PACKAGE_SOURCE_LOCAL_FILE)
            }
            // ENFORCE_UPDATE_OWNERSHIP is in the github flavor's manifest, like the receiver.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                setRequestUpdateOwnership(true)
            }
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                apk.inputStream().use { input ->
                    session.openWrite("base.apk", 0, apk.length()).use { output ->
                        input.copyTo(output, 1 shl 16)
                        session.fsync(output)
                    }
                }
                val intent = Intent(context, UpdateReceiver::class.java).setPackage(context.packageName)
                // Mutable: the installer adds the status to it.
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    (if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0)
                session.commit(PendingIntent.getBroadcast(context, id, intent, flags).intentSender)
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }.exceptionOrNull()?.let(e::addSuppressed)
            throw e
        }
    }

    /** From [UpdateReceiver]. */
    internal fun installResult(context: Context, status: Int, message: String?, confirm: Intent?) {
        Log.i(TAG, "install status $status $message")
        if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) Session.awaitingResult = false
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                if (confirm == null) return fail(R.string.update_failed_install)
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                    showConfirmation(context, confirm)
                } else {
                    confirmation = confirm
                }
            }
            // Android restarts Keycove on the new version.
            PackageInstaller.STATUS_SUCCESS -> _release.value = null
            PackageInstaller.STATUS_FAILURE_ABORTED -> fail(R.string.update_canceled)
            PackageInstaller.STATUS_FAILURE_CONFLICT -> fail(R.string.update_failed_conflict)
            else -> fail(R.string.update_failed_install)
        }
    }

    /** When Keycove comes to the front: the installer's confirmation it couldn't show from the background. */
    fun resumed(context: Context) {
        val confirm = confirmation ?: return
        confirmation = null
        showConfirmation(context, confirm)
    }

    private fun showConfirmation(context: Context, confirm: Intent) {
        // The installer's screen isn't leaving the app.
        Session.awaitingResult = true
        try {
            context.startActivity(confirm)
        } catch (e: Exception) {
            Problems.note("update", "confirm", e)
            Session.awaitingResult = false
            fail(R.string.update_failed_install)
        }
    }
}

/** Release notes are Markdown; the dialog shows them as plain text. */
internal fun plainNotes(markdown: String): String = markdown
    .replace("\r\n", "\n")
    .lines()
    .joinToString("\n") { line ->
        line.trimEnd()
            .replace(Regex("""^\s{0,3}#{1,6}\s*"""), "")
            .replace(Regex("""^(\s*)[*+-]\s+"""), "$1• ")
            .replace(Regex("""!?\[([^\]]*)]\([^)]*\)"""), "$1")
            .replace(Regex("""\*\*(.+?)\*\*|__(.+?)__"""), "$1$2")
            .replace(Regex("""(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])"""), "$1")
            .replace(Regex("""`([^`]*)`"""), "$1")
    }
    .replace(Regex("\n{3,}"), "\n\n")
    .trim()
