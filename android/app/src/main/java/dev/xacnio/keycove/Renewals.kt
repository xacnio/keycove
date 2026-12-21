// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import uniffi.keycove_mobile.isUnlocked
import uniffi.keycove_mobile.renewalAlerts
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.Instant
import java.util.TimeZone
import kotlin.concurrent.thread

/**
 * Renewal reminder notifications. Only due times and count-only texts (never item names) are kept,
 * per profile, so the alarm can be re-armed after reboot or clock change without the vault.
 */
object Renewals {
    const val CHANNEL = "renewals"
    private const val NOTIFICATION_ID = 4107
    private const val ALARM_REQUEST = 4107
    private const val ENABLED_KEY = "renewal_notifications"
    private const val HOUR_KEY = "renewal_hour"
    private const val ASKED_KEY = "renewal_permission_asked"

    /** Missed notifications are still shown up to this age. */
    private const val STALE_MS = 12 * 60 * 60 * 1000L

    /** [day] is the local epoch day the library placed it on. */
    private data class Alert(val day: Long, val hour: Int, val title: String, val body: String) {
        /** Resolved in the current zone so DST changes and travel keep the hour. */
        fun at(): Long = LocalDate.ofEpochDay(day).atTime(hour, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    }

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val recompute = Runnable { compute() }

    private fun settings(): SharedPreferences = Session.prefs()
    private fun store(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences("keycove_renewals", Context.MODE_PRIVATE)

    private fun key(profile: String) = "alerts.$profile"

    fun init(context: Context) {
        app = context.applicationContext
        createChannel(app)
    }

    var enabled: Boolean
        get() = settings().getBoolean(ENABLED_KEY, Session.defaults.renewalNotifications)
        set(value) {
            settings().edit().putBoolean(ENABLED_KEY, value).apply()
            if (value) soon(0) else clear()
        }

    var hour: Int
        get() = settings().getInt(HOUR_KEY, Session.defaults.renewalHour.toInt())
        set(value) {
            settings().edit().putInt(HOUR_KEY, value).apply()
            soon(0)
        }

    val hourChoices: List<Int> get() = Session.defaults.renewalHourChoices.map { it.toInt() }

    fun allowed(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return false
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return false
        val channel = manager.getNotificationChannel(CHANNEL)
        return channel == null || channel.importance != NotificationManager.IMPORTANCE_NONE
    }

    /** Android 13+: asked once from an item's reminder, then only from the setting. */
    fun needsAsking(context: Context): Boolean =
        Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED

    fun shouldAskForItem(context: Context): Boolean =
        enabled && needsAsking(context) && !settings().getBoolean(ASKED_KEY, false)

    fun noteAsked() {
        settings().edit().putBoolean(ASKED_KEY, true).apply()
    }

    /** Debounced: quick successive calls make one pass. */
    fun soon(delayMs: Long = 1_500) {
        handler.removeCallbacks(recompute)
        handler.postDelayed(recompute, delayMs)
    }

    private fun compute() {
        if (!isUnlocked()) return
        if (!enabled) return
        val profile = Profiles.activeId
        val chosenHour = hour
        val anyReminder = Session.itemList.value.any { it.renewEveryDays != null }
        thread(name = "keycove-renewal-alerts", isDaemon = true) {
            val alerts = if (!anyReminder) {
                emptyList()
            } else {
                val now = System.currentTimeMillis()
                val offsetMinutes = TimeZone.getDefault().getOffset(now) / 60_000
                val schedule = try {
                    renewalAlerts(now, offsetMinutes, chosenHour.toUInt())
                } catch (_: Exception) {
                    return@thread
                }
                // Same offset the library used.
                val offset = ZoneOffset.ofTotalSeconds(offsetMinutes * 60)
                schedule.alerts.map {
                    Alert(Instant.ofEpochMilli(it.atMs).atOffset(offset).toLocalDate().toEpochDay(), chosenHour, it.title, it.body)
                }
            }
            handler.post {
                // Profile switch, lock or setting change meanwhile: stale pass.
                if (!enabled || Profiles.activeId != profile || !isUnlocked()) return@post
                save(app, profile, alerts)
                arm(app)
            }
        }
    }

    private fun clear() {
        handler.removeCallbacks(recompute)
        store(app).edit().clear().apply()
        cancelAlarm(app)
        NotificationManagerCompat.from(app).cancel(NOTIFICATION_ID)
    }

    fun profileChanged() {
        arm(app)
    }

    fun forget(profile: String) {
        store(app).edit().remove(key(profile)).apply()
    }

    private fun load(context: Context, profile: String): List<Alert> {
        val text = store(context).getString(key(profile), null) ?: return emptyList()
        return try {
            val array = JSONArray(text)
            (0 until array.length()).map { index ->
                val entry = array.getJSONObject(index)
                Alert(entry.getLong("day"), entry.getInt("hour"), entry.getString("title"), entry.getString("body"))
            }
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun save(context: Context, profile: String, alerts: List<Alert>) {
        val array = JSONArray()
        alerts.forEach {
            array.put(JSONObject().put("day", it.day).put("hour", it.hour).put("title", it.title).put("body", it.body))
        }
        store(context).edit().apply {
            if (alerts.isEmpty()) remove(key(profile)) else putString(key(profile), array.toString())
        }.apply()
    }

    /** Posts the latest due alert (unless stale), drops past ones, and arms for the next. */
    fun arm(context: Context) {
        val profile = Profiles.activeId
        if (!enabled) {
            cancelAlarm(context)
            return
        }
        val now = System.currentTimeMillis()
        val all = load(context, profile).sortedBy { it.at() }
        // Inexact alarms may fire a little early.
        val (past, future) = all.partition { it.at() <= now + 60_000 }
        past.lastOrNull()?.takeIf { now - it.at() < STALE_MS }?.let { post(context, it) }
        if (past.isNotEmpty()) save(context, profile, future)
        val next = future.firstOrNull()
        if (next == null) cancelAlarm(context) else setAlarm(context, next.at())
    }

    private fun alarmIntent(context: Context, create: Boolean): PendingIntent? {
        val intent = Intent(context, RenewalAlarmReceiver::class.java)
        val flags = PendingIntent.FLAG_IMMUTABLE or if (create) PendingIntent.FLAG_UPDATE_CURRENT else PendingIntent.FLAG_NO_CREATE
        return PendingIntent.getBroadcast(context, ALARM_REQUEST, intent, flags)
    }

    private fun setAlarm(context: Context, at: Long) {
        val alarms = context.getSystemService(AlarmManager::class.java) ?: return
        val pending = alarmIntent(context, true) ?: return
        // Inexact (no exact-alarm permission).
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pending)
    }

    private fun cancelAlarm(context: Context) {
        val pending = alarmIntent(context, false) ?: return
        context.getSystemService(AlarmManager::class.java)?.cancel(pending)
        pending.cancel()
    }

    private fun createChannel(context: Context) {
        val channel = NotificationChannel(CHANNEL, context.getString(R.string.renewal_notify_channel), NotificationManager.IMPORTANCE_DEFAULT)
        channel.description = context.getString(R.string.renewal_notifications_text)
        context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(channel)
    }

    private fun post(context: Context, alert: Alert) {
        if (!allowed(context)) return
        createChannel(context)
        val open = Intent(context, MainActivity::class.java)
            .setAction(Shortcuts.ACTION)
            .putExtra(Shortcuts.EXTRA, Shortcuts.RENEWALS)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val tap = PendingIntent.getActivity(context, NOTIFICATION_ID, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        // Lock screen version: no details.
        val public = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_logo)
            .setContentTitle(context.getString(R.string.app_name))
            .setContentText(context.getString(R.string.renewal))
            .build()
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_logo)
            .setContentTitle(alert.title)
            .setContentText(alert.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(alert.body))
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setContentIntent(tap)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(NOTIFICATION_ID, notification)
        } catch (_: SecurityException) {
        }
    }
}

class RenewalAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Renewals.arm(context)
    }
}

class RenewalRestoreReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_TIME_CHANGED,
            Intent.ACTION_TIMEZONE_CHANGED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            -> Renewals.arm(context)
        }
    }
}
