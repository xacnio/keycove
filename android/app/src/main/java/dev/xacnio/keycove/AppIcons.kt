// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes

/** Switchable launcher icon: one activity-alias per icon, only the chosen one enabled. */
object AppIcons {
    class Icon(val id: String, @StringRes val label: Int, @DrawableRes val preview: Int) {
        val alias: String get() = "dev.xacnio.keycove.AppIcon" + id.replaceFirstChar { it.uppercase() }
    }

    const val DEFAULT = "violet"

    val ALL = listOf(
        Icon("violet", R.string.app_icon_violet, R.drawable.app_icon_violet_preview),
        Icon("blue", R.string.app_icon_blue, R.drawable.app_icon_blue_preview),
        Icon("cyan", R.string.app_icon_cyan, R.drawable.app_icon_cyan_preview),
        Icon("green", R.string.app_icon_green, R.drawable.app_icon_green_preview),
        Icon("amber", R.string.app_icon_amber, R.drawable.app_icon_amber_preview),
        Icon("orange", R.string.app_icon_orange, R.drawable.app_icon_orange_preview),
        Icon("pink", R.string.app_icon_pink, R.drawable.app_icon_pink_preview),
        Icon("red", R.string.app_icon_red, R.drawable.app_icon_red_preview),
        Icon("aurora", R.string.app_icon_aurora, R.drawable.app_icon_aurora_preview),
        Icon("night", R.string.app_icon_night, R.drawable.app_icon_night_preview),
        Icon("fold", R.string.app_icon_fold, R.drawable.app_icon_fold_preview),
        Icon("channel", R.string.app_icon_channel, R.drawable.app_icon_channel_preview),
        Icon("cove", R.string.app_icon_cove, R.drawable.app_icon_cove_preview),
        Icon("harbour", R.string.app_icon_harbour, R.drawable.app_icon_harbour_preview),
        Icon("mono", R.string.app_icon_mono, R.drawable.app_icon_mono_preview),
    )

    private fun byId(id: String?): Icon = ALL.firstOrNull { it.id == id } ?: ALL.first()

    fun current(context: Context): Icon = chosen ?: lookUp(context).also { chosen = it }

    /** Cached: asking the package manager is slow. */
    @Volatile private var chosen: Icon? = null

    /** Serialized off the main thread: each switch is a slow package manager call. */
    private val switcher = java.util.concurrent.Executors.newSingleThreadExecutor()

    private fun lookUp(context: Context): Icon {
        val packages = context.packageManager
        return ALL.firstOrNull { icon ->
            when (packages.getComponentEnabledSetting(ComponentName(context, icon.alias))) {
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
                PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> icon.id == DEFAULT
                else -> false
            }
        } ?: byId(DEFAULT)
    }

    /** Enables the chosen alias before disabling the others, or the launcher drops the app. */
    fun set(context: Context, id: String) {
        val chosen = byId(id)
        this.chosen = chosen
        val app = context.applicationContext
        switcher.execute { apply(app, chosen) }
    }

    private fun apply(context: Context, chosen: Icon) {
        val packages = context.packageManager
        fun state(icon: Icon, on: Boolean) = packages.setComponentEnabledSetting(
            ComponentName(context, icon.alias),
            if (on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
            PackageManager.DONT_KILL_APP,
        )
        state(chosen, true)
        ALL.filter { it !== chosen }.forEach { state(it, false) }
        // The system drops dynamic shortcuts of a disabled launcher entry.
        Shortcuts.publish(context)
    }
}
