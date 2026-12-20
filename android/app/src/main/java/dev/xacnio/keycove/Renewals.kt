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
 * Renewal reminder notifications (`keycove_core::organize::renewal_alerts`). While the vault is
 * open, after unlocking and after items change, the library works out when the reminders fall due
 * or come within a week; only those moments and their count-only texts (never an item's name) are
 * kept here, in prefs of their own, one list per profile. One alarm waits for the active profile's
 * next one; when it goes off it posts the notification and waits for the one after. After a
 * restart, a clock or time-zone change or an update, the alarm is set again from the kept list
 * without opening the vault.
 */
object Renewals {
    const val CHANNEL = "renewals"
    private const val NOTIFICATION_ID = 4107
    private const val ALARM_REQUEST = 4107
    private const val ENABLED_KEY = "renewal_notifications"
    private const val HOUR_KEY = "renewal_hour"
    private const val ASKED_KEY = "renewal_permission_asked"

    /** A missed notification (the phone off, the clock moved) is still shown when no older than this. */
    private const val STALE_MS = 12 * 60 * 60 * 1000L

    /** One notification: the local day it falls on (as the library placed it), the hour, its texts. */
    private data class Alert(val day: Long, val hour: Int, val title: String, val body: String) {
        /** When, in the phone's time zone now (so a summer-time change or a trip keeps the hour). */
        fun at(): Long = LocalDate.ofEpochDay(day).atTime(hour, 0).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    }

    private lateinit var app: Context
    private val handler = Handler(Looper.getMainLooper())
    private val recompute = Runnable { compute() }

    /** The app-wide settings live with the others; the kept alerts in a file of their own. */
    private fun settings(): SharedPreferences = Session.prefs()
    private fun store(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences("keycove_renewals", Context.MODE_PRIVATE)

    private fun key(profile: String) = "alerts.$profile"

    fun init(context: Context) {
        app = context.applicationContext
        createChannel(app)
    }

    /** "Renewal notifications" (on unless turned off; the library's default). */
    var enabled: Boolean
        get() = settings().getBoolean(ENABLED_KEY, Session.defaults.renewalNotifications)
        set(value) {
            settings().edit().putBoolean(ENABLED_KEY, value).apply()
            if (value) soon(0) else clear()
        }

    /** The hour of the day the notifications come at (one of the library's choices). */
    var hour: Int
        get() = settings().getInt(HOUR_KEY, Session.defaults.renewalHour.toInt())
        set(value) {
            settings().edit().putInt(HOUR_KEY, value).apply()
            soon(0)
        }

    val hourChoices: List<Int> get() = Session.defaults.renewalHourChoices.map { it.toInt() }

    /** Whether Android lets Keycove post (the Android 13 permission, or notifications turned off for the app). */
    fun allowed(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return false
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return false
        val channel = manager.getNotificationChannel(CHANNEL)
        return channel == null || channel.importance != NotificationManager.IMPORTANCE_NONE
    }

    /** Android 13+ asks for the permission; asked once from an item's reminder, then only from the setting. */
    fun needsAsking(context: Context): Boolean =
        Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED

    /** Whether setting a reminder on an item should ask for the permission (the first time only). */
    fun shouldAskForItem(context: Context): Boolean =
        enabled && needsAsking(context) && !settings().getBoolean(ASKED_KEY, false)

    fun noteAsked() {
        settings().edit().putBoolean(ASKED_KEY, true).apply()
    }

    /**
     * Works the schedule out again a moment from now (after unlocking, an edit, a sync): calls in
     * quick succession make one pass.
     */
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
                // The local day the library placed each one on, with the same offset it used.
                val offset = ZoneOffset.ofTotalSeconds(offsetMinutes * 60)
                schedule.alerts.map {
                    Alert(Instant.ofEpochMilli(it.atMs).atOffset(offset).toLocalDate().toEpochDay(), chosenHour, it.title, it.body)
                }
            }
            handler.post {
                // A profile switch, a lock or the setting turned off meanwhile: this pass is stale.
                if (!enabled || Profiles.activeId != profile || !isUnlocked()) return@post
                save(app, profile, alerts)
                arm(app)
            }
        }
    }

    /** The setting turned off: no alarm, no kept alerts (any profile's), no notification. */
    private fun clear() {
        handler.removeCallbacks(recompute)
        store(app).edit().clear().apply()
        cancelAlarm(app)
        NotificationManagerCompat.from(app).cancel(NOTIFICATION_ID)
    }

    /** After a profile switch: the new profile's kept alerts replace the old one's alarm. */
    fun profileChanged() {
        arm(app)
    }

    /** A removed profile's kept alerts. */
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

    /**
     * Brings the alarm in line with the active profile's kept alerts: posts the latest one whose
     * time has come (if it is not stale), drops those, and waits for the next. Runs from the alarm,
     * after a restart or clock change, and in the app after a new schedule is kept.
     */
    fun arm(context: Context) {
        val profile = Profiles.activeId
        if (!enabled) {
            cancelAlarm(context)
            return
        }
        val now = System.currentTimeMillis()
        val all = load(context, profile).sortedBy { it.at() }
        // An inexact alarm may come a little early: a minute's slack.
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
        // Inexact (no exact-alarm permission), and allowed to wake the phone from idle.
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
        // Opens the renewals list (after unlocking).
        val open = Intent(context, MainActivity::class.java)
            .setAction(Shortcuts.ACTION)
            .putExtra(Shortcuts.EXTRA, Shortcuts.RENEWALS)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val tap = PendingIntent.getActivity(context, NOTIFICATION_ID, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        // On the lock screen: only that there is a reminder.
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

/** The alarm for the next renewal notification. */
class RenewalAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Renewals.arm(context)
    }
}

/** After a restart, a clock or time-zone change, or an update: sets the alarm again from the kept alerts. */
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
