// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.annotation.RequiresApi
import dev.xacnio.keycove.sync.CloudSync
import dev.xacnio.keycove.ui.settings.AppInfo
import uniffi.keycove_mobile.noteCrash
import uniffi.keycove_mobile.noteProblem
import uniffi.keycove_mobile.problemReport
import uniffi.keycove_mobile.startProblemLog
import java.io.File
import java.time.Instant
import java.util.Locale

/**
 * The problem log and the report the user can email. Nothing is sent by itself. Exceptions are
 * written as class and method names: a message can hold a site, a file name or an account.
 */
object Problems {
    private const val TAG = "Keycove"
    private const val PREFS = "problems"
    private const val SEEN = "exits_seen"
    private const val SUBJECT = "Keycove problem report"
    private const val FRAMES = 14

    /** Before anything else that can fail. */
    fun init(context: Context) {
        startProblemLog(File(context.noBackupFilesDir, "problems.log").path, BuildConfig.VERSION_NAME)
        val system = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            runCatching { noteCrash("app", trace(error)) }
            system?.uncaughtException(thread, error)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Thread { runCatching { noteExits(context) } }.start()
        }
    }

    fun note(area: String, event: String, error: Throwable) {
        Log.w(TAG, "$area: $event", error)
        val place = error.stackTrace.firstOrNull { it.className.startsWith("dev.xacnio.") }?.let { ":" + frame(it) }.orEmpty()
        noteProblem(area, event, error.javaClass.name + place)
    }

    private fun frame(at: StackTraceElement) = "${at.className.removePrefix("dev.xacnio.")}.${at.methodName}:${at.lineNumber}"

    /** Each cause with its first frames. */
    private fun trace(error: Throwable): String =
        generateSequence(error) { it.cause }.take(3).joinToString("<") { cause ->
            (listOf(cause.javaClass.name) + cause.stackTrace.take(FRAMES).map(::frame)).joinToString(",")
        }

    /** Crashes in native code and freezes, which only the system sees. It tells of them at the next start. */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun noteExits(context: Context) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val seen = prefs.getLong(SEEN, 0L)
        val exits = context.getSystemService(ActivityManager::class.java)?.getHistoricalProcessExitReasons(null, 0, 10).orEmpty()
            .filter { it.timestamp > seen }
            .sortedBy { it.timestamp }
        for (exit in exits) {
            val event = when (exit.reason) {
                ApplicationExitInfo.REASON_CRASH_NATIVE -> "native-crash"
                ApplicationExitInfo.REASON_ANR -> "not-responding"
                ApplicationExitInfo.REASON_INITIALIZATION_FAILURE -> "start-failed"
                else -> continue
            }
            noteProblem("app", event, "status:${exit.status},at:${Instant.ofEpochMilli(exit.timestamp)}")
        }
        exits.lastOrNull()?.let { prefs.edit().putLong(SEEN, it.timestamp).apply() }
    }

    /** The app and the phone, in English for the developer. Nothing about the vault or its owner. */
    private fun facts(context: Context): List<String> {
        val on = { value: Boolean -> if (value) "on" else "off" }
        return listOf(
            "Keycove ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) for Android, ${BuildConfig.FLAVOR} ${BuildConfig.BUILD_TYPE}",
            "System: Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), patch ${Build.VERSION.SECURITY_PATCH}",
            "Phone: ${Build.MANUFACTURER} ${Build.MODEL}, ${Build.SUPPORTED_ABIS.firstOrNull().orEmpty()}",
            "Language: ${Locale.getDefault().toLanguageTag()}",
            "AutoFill: ${on(Features.autofillOn(context))}, accessibility: ${on(Features.accessibilityOn(context))}, passkeys: ${on(Features.passkeysOn(context))}",
            "Sync: ${CloudSync.status.value.provider?.name ?: "off"}",
        )
    }

    /** Exactly what the email holds. */
    fun report(context: Context): String = problemReport(context.getString(R.string.report_prompt), facts(context))

    /** Opens a mail app with the report written. False when there is none. */
    fun send(context: Context): Boolean {
        val intent = Intent(Intent.ACTION_SEND).apply {
            // Only mail apps are offered, not everything that takes text.
            selector = Intent(Intent.ACTION_SENDTO, Uri.parse("mailto:"))
            putExtra(Intent.EXTRA_EMAIL, arrayOf(AppInfo.EMAIL))
            putExtra(Intent.EXTRA_SUBJECT, SUBJECT)
            putExtra(Intent.EXTRA_TEXT, report(context))
        }
        return try {
            context.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }
}
