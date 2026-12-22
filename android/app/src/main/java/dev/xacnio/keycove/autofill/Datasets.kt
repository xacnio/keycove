// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.autofill

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.app.slice.Slice
import android.content.Context
import android.content.Intent
import android.content.IntentSender
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import android.service.autofill.Dataset
import android.service.autofill.FillResponse
import android.service.autofill.InlinePresentation
import android.service.autofill.SaveInfo
import android.view.autofill.AutofillValue
import android.view.inputmethod.InlineSuggestionsRequest
import android.widget.RemoteViews
import android.widget.inline.InlinePresentationSpec
import androidx.annotation.RequiresApi
import androidx.autofill.inline.UiVersions
import androidx.autofill.inline.v1.InlineSuggestionUi
import dev.xacnio.keycove.R
import uniffi.keycove_mobile.Item
import uniffi.keycove_mobile.credentials
import uniffi.keycove_mobile.fillOneTimeCodeOn
import uniffi.keycove_mobile.totpCode
import java.util.concurrent.atomic.AtomicInteger

object Datasets {
    private val requestCodes = AtomicInteger(1)

    private fun presentation(context: Context, title: String, subtitle: String?, icon: Int): RemoteViews =
        RemoteViews(context.packageName, R.layout.autofill_item).apply {
            setTextViewText(R.id.title, title)
            if (subtitle.isNullOrBlank()) {
                setViewVisibility(R.id.subtitle, android.view.View.GONE)
            } else {
                setTextViewText(R.id.subtitle, subtitle)
            }
            setImageViewResource(R.id.icon, icon)
        }

    /** Inline keyboard chip (Android 11+). */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun inline(
        context: Context,
        spec: InlinePresentationSpec,
        title: String,
        subtitle: String?,
        pinned: Boolean = false,
        iconOnly: Boolean = false,
    ): InlinePresentation? {
        if (!UiVersions.getVersions(spec.style).contains(UiVersions.INLINE_UI_VERSION_1)) return null
        // Opened on long press of the chip.
        val attribution = PendingIntent.getActivity(
            context, 0, Intent(context, dev.xacnio.keycove.MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val content = InlineSuggestionUi.newContentBuilder(attribution)
            .setStartIcon(
                // Keyboards tint chip icons; keep the logo's own colours.
                Icon.createWithResource(context, R.drawable.ic_inline).setTintBlendMode(android.graphics.BlendMode.DST),
            )
        if (iconOnly) {
            // A pinned chip is squeezed narrow and clips titles to junk ("ove'"): logo only, words for a11y.
            content.setContentDescription(title)
        } else {
            content.setTitle(title).setContentDescription(title)
            if (!subtitle.isNullOrBlank()) content.setSubtitle(subtitle)
        }
        val slice: Slice = content.build().slice
        return InlinePresentation(slice, spec, pinned)
    }

    class Inline(private val request: InlineSuggestionsRequest?) {
        private var used = 0

        /** [reserve] keeps slots for later chips; logins pass 1 so the pinned search chip always fits. */
        @RequiresApi(Build.VERSION_CODES.R)
        fun next(reserve: Int = 0): InlinePresentationSpec? {
            val request = request ?: return null
            if (used >= (request.maxSuggestionCount - reserve).coerceAtLeast(1)) return null
            val specs = request.inlinePresentationSpecs
            if (specs.isEmpty()) return null
            return specs[minOf(used++, specs.size - 1)]
        }
    }

    enum class Slot { Username, Password, Code }

    @SuppressLint("NewApi")
    @Suppress("DEPRECATION")
    private fun Dataset.Builder.put(
        form: Form,
        values: (Slot) -> AutofillValue?,
        presentation: RemoteViews,
        inline: InlinePresentation?,
    ) {
        val slots = form.usernameIds.map { it to Slot.Username } + form.passwordIds.map { it to Slot.Password } +
            form.codeIds.map { it to Slot.Code }
        val filled = slots.map { (id, slot) -> id to values(slot) }
        // An opener names every field; a filling dataset leaves out fields it has no value for.
        val opener = filled.all { it.second == null }
        filled.forEach { (id, value) ->
            if (value == null && !opener) return@forEach
            if (inline != null) setValue(id, value, presentation, inline) else setValue(id, value, presentation)
        }
    }

    private fun loginValues(filled: uniffi.keycove_mobile.Credentials): (Slot) -> AutofillValue? = { slot ->
        when (slot) {
            Slot.Username -> AutofillValue.forText(filled.username)
            Slot.Password -> AutofillValue.forText(filled.password)
            Slot.Code -> filled.totp?.let(AutofillValue::forText)
        }
    }

    /** A match that is only a guess opens Keycove to ask first; null when it may fill directly. */
    private fun asks(context: Context, form: Form, item: Item, subtitle: String, inline: Inline): Dataset? {
        FillCheck.question(context, item, form.packageName, form.site, codes = form.isCodeOnly) ?: return null
        return opener(context, form, item.title, subtitle, sender(context, form, autoFill = false, itemId = item.id), inline, reserve = 1)
    }

    @SuppressLint("NewApi")
    fun login(context: Context, form: Form, item: Item, inline: Inline): Dataset {
        asks(context, form, item, item.subtitle, inline)?.let { return it }
        val filled = credentials(item.id, false)
        val subtitle = item.subtitle.ifBlank { filled.username }
        val presentation = presentation(context, item.title, subtitle, R.drawable.ic_inline)
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) inline.next(reserve = 1)?.let { inline(context, it, item.title, subtitle) } else null
        return Dataset.Builder().apply {
            put(form, loginValues(filled), presentation, chip)
            // Fills without Keycove running: the id lets the next request link it.
            AppLinking.datasetId(context, form, item)?.let { setId(it) }
        }.build()
    }

    /** Current code; the framework asks again when the field is refocused. */
    @SuppressLint("NewApi")
    fun code(context: Context, form: Form, item: Item, inline: Inline): Dataset? {
        val subtitle = listOf(context.getString(R.string.one_time_code), item.subtitle).filter(String::isNotBlank).joinToString(" · ")
        asks(context, form, item, subtitle, inline)?.let { return it }
        val code = totpCode(item.id)?.code ?: return null
        val presentation = presentation(context, item.title, subtitle, R.drawable.ic_inline)
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) inline.next(reserve = 1)?.let { inline(context, it, item.title, subtitle) } else null
        return Dataset.Builder().apply {
            put(form, { slot -> if (slot == Slot.Code) AutofillValue.forText(code) else null }, presentation, chip)
            AppLinking.datasetId(context, form, item)?.let { setId(it) }
        }.build()
    }

    /** Opens Keycove (unlock or search), then fills the pick. */
    @SuppressLint("NewApi")
    fun opener(context: Context, form: Form, title: String, subtitle: String?, sender: IntentSender, inline: Inline, pinned: Boolean = false, reserve: Int = 0): Dataset {
        val presentation = presentation(context, title, subtitle, R.drawable.ic_inline)
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            inline.next(reserve)?.let { inline(context, it, title, subtitle, pinned, iconOnly = pinned) }
        } else {
            null
        }
        return Dataset.Builder().apply {
            put(form, { null }, presentation, chip)
            setAuthentication(sender)
        }.build()
    }

    fun sender(context: Context, form: Form, autoFill: Boolean, itemId: String? = null): IntentSender {
        val intent = AutofillActivity.intent(context, form, autoFill, itemId)
        return activitySender(context, requestCodes.getAndIncrement(), intent, PendingIntent.FLAG_MUTABLE)
    }

    /**
     * Never-save blocks only new logins, so updates are still offered: [neverAsk] only when nothing
     * could be updated (locked, or no login for the page). Else the library decides (`saveOfferOn`).
     */
    fun saveInfo(form: Form, neverAsk: Boolean = false): SaveInfo? {
        if (neverAsk) return null
        if (form.passwordIds.isEmpty()) return heldUsername(form)
        val type = SaveInfo.SAVE_DATA_TYPE_PASSWORD or (if (form.usernameIds.isEmpty()) 0 else SaveInfo.SAVE_DATA_TYPE_USERNAME)
        return SaveInfo.Builder(type, form.passwordIds.toTypedArray())
            .apply { if (form.usernameIds.isNotEmpty()) setOptionalIds(form.usernameIds.toTypedArray()) }
            .build()
    }

    /**
     * Two-step sign-in, username screen: held with `FLAG_DELAY_SAVE` (Android 10+) and passed to the
     * password screen's save in `SaveRequest.fillContexts` ([Form.earlierUsername]).
     */
    private fun heldUsername(form: Form): SaveInfo? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !form.isUsernameOnly) return null
        return SaveInfo.Builder(SaveInfo.SAVE_DATA_TYPE_USERNAME, form.usernameIds.toTypedArray())
            .setFlags(SaveInfo.FLAG_DELAY_SAVE)
            .build()
    }

    /** Never-save page or app excluded from saving. Uses the hints, so it works while locked. */
    fun neverAsk(form: Form): Boolean =
        NeverSave.hinted(form.pages) || ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)

    /** A held username screen is also marked in client state ([HELD_USERNAME]). */
    fun setSave(response: FillResponse.Builder, form: Form, neverAsk: Boolean) {
        val info = saveInfo(form, neverAsk) ?: return
        response.setSaveInfo(info)
        if (form.passwordIds.isEmpty()) response.setClientState(Bundle().apply { putBoolean(HELD_USERNAME, true) })
    }

    const val HELD_USERNAME = "keycove.held_username"

    /** For a code field, the one-time code. */
    fun picked(context: Context, form: Form, item: Item): Dataset {
        val presentation = presentation(context, item.title, item.subtitle, R.drawable.ic_inline)
        if (form.isCodeOnly) {
            val code = fillOneTimeCodeOn(item.id, listOfNotNull(form.site))
            return Dataset.Builder().apply {
                put(form, { slot -> if (slot == Slot.Code) code?.let(AutofillValue::forText) else null }, presentation, null)
            }.build()
        }
        val filled = credentials(item.id, true)
        return Dataset.Builder().apply {
            put(form, loginValues(filled), presentation, null)
        }.build()
    }

    /** [claimed]: the app only says it shows this site. It then always gets the search, and logins only once the user agreed to them there. */
    fun response(context: Context, form: Form, found: List<Item>, inlineRequest: InlineSuggestionsRequest?, claimed: Boolean = false): FillResponse? {
        val inline = Inline(inlineRequest)
        val builder = FillResponse.Builder()
        val matches = if (claimed) {
            found.filter { FillCheck.question(context, it, form.packageName, form.site, codes = form.isCodeOnly) == null }
        } else {
            found
        }
        // No match: no "Search Keycove" on every web form, only the save offer.
        if (matches.isEmpty() && !claimed) {
            val neverAsk = neverAsk(form)
            if (saveInfo(form, neverAsk) == null) return null
            setSave(builder, form, neverAsk)
            return builder.build()
        }
        // Keyboard chips are few, but the dropdown lists every match.
        if (form.isCodeOnly) {
            matches.take(12).forEach { item -> code(context, form, item, inline)?.let(builder::addDataset) }
        } else {
            matches.take(12).forEach { builder.addDataset(login(context, form, it, inline)) }
        }
        builder.addDataset(
            opener(
                context, form, context.getString(R.string.autofill_search), null,
                sender(context, form, autoFill = false), inline, pinned = matches.isNotEmpty(),
            ),
        )
        setSave(builder, form, neverAsk = found.isEmpty() && neverAsk(form))
        return builder.build()
    }
}

/** Android 14+ starts it from the background only if Keycove opts in; the form's app may be gone. */
fun activitySender(context: Context, requestCode: Int, intent: Intent, mutability: Int): IntentSender {
    val options = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        android.app.ActivityOptions.makeBasic()
            .setPendingIntentCreatorBackgroundActivityStartMode(android.app.ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED)
            .toBundle()
    } else {
        null
    }
    return PendingIntent.getActivity(context, requestCode, intent, PendingIntent.FLAG_CANCEL_CURRENT or mutability, options).intentSender
}
