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
import uniffi.keycove_mobile.fillOneTimeCode
import uniffi.keycove_mobile.totpCode
import java.util.concurrent.atomic.AtomicInteger

/** Builds what the autofill service offers: logins to fill, "unlock", "search the vault". */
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

    /** The chip shown in the keyboard (Android 11+), when the keyboard asked for them. */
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
        // Opened on long press of the chip: Keycove itself.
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
            // A pinned chip is squeezed narrow, which clips a title to a meaningless slice ("ove'").
            // Show only the logo and keep the words for screen readers.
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

        /**
         * The spec for the next chip, while the keyboard takes more. [reserve] keeps that many of
         * the keyboard's slots free for chips still to come — logins pass 1 so the pinned "search"
         * chip always gets a slot and every account stays reachable from the keyboard.
         */
        @RequiresApi(Build.VERSION_CODES.R)
        fun next(reserve: Int = 0): InlinePresentationSpec? {
            val request = request ?: return null
            if (used >= (request.maxSuggestionCount - reserve).coerceAtLeast(1)) return null
            val specs = request.inlinePresentationSpecs
            if (specs.isEmpty()) return null
            return specs[minOf(used++, specs.size - 1)]
        }
    }

    /** Which field of a form a value goes in. */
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
        // An entry that opens Keycove fills nothing yet and names every field; one that fills
        // leaves out what it has no value for (a code field, for a login without a code).
        val opener = filled.all { it.second == null }
        filled.forEach { (id, value) ->
            if (value == null && !opener) return@forEach
            if (inline != null) setValue(id, value, presentation, inline) else setValue(id, value, presentation)
        }
    }

    /** What a login fills: the username and password, and its current code where the form asks for one. */
    private fun loginValues(filled: uniffi.keycove_mobile.Credentials): (Slot) -> AutofillValue? = { slot ->
        when (slot) {
            Slot.Username -> AutofillValue.forText(filled.username)
            Slot.Password -> AutofillValue.forText(filled.password)
            Slot.Code -> filled.totp?.let(AutofillValue::forText)
        }
    }

    /** A login, filled as soon as it is picked. */
    @SuppressLint("NewApi")
    fun login(context: Context, form: Form, item: Item, inline: Inline): Dataset {
        val filled = credentials(item.id, false)
        val subtitle = item.subtitle.ifBlank { filled.username }
        val presentation = presentation(context, item.title, subtitle, R.drawable.ic_inline)
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) inline.next(reserve = 1)?.let { inline(context, it, item.title, subtitle) } else null
        return Dataset.Builder().apply {
            put(form, loginValues(filled), presentation, chip)
            // Picked in an app, it fills without Keycove running: the id lets the next request link it.
            AppLinking.datasetId(context, form, item)?.let { setId(it) }
        }.build()
    }

    /**
     * A login's or authenticator's one-time code for a code field: the code as it is now (the
     * framework asks again when the field is focused again).
     */
    @SuppressLint("NewApi")
    fun code(context: Context, form: Form, item: Item, inline: Inline): Dataset? {
        val code = totpCode(item.id)?.code ?: return null
        val subtitle = listOf(context.getString(R.string.one_time_code), item.subtitle).filter(String::isNotBlank).joinToString(" · ")
        val presentation = presentation(context, item.title, subtitle, R.drawable.ic_inline)
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) inline.next(reserve = 1)?.let { inline(context, it, item.title, subtitle) } else null
        return Dataset.Builder().apply {
            put(form, { slot -> if (slot == Slot.Code) AutofillValue.forText(code) else null }, presentation, chip)
            AppLinking.datasetId(context, form, item)?.let { setId(it) }
        }.build()
    }

    /** An entry that opens Keycove (to unlock, or to search), then fills what was picked. */
    @SuppressLint("NewApi")
    fun opener(context: Context, form: Form, title: String, subtitle: String?, sender: IntentSender, inline: Inline, pinned: Boolean = false): Dataset {
        val presentation = presentation(context, title, subtitle, R.drawable.ic_inline)
        // Pinned, so the keyboard shows it as a narrow icon chip: give it just the logo, not a
        // title it would clip to garbage.
        val chip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            inline.next()?.let { inline(context, it, title, subtitle, pinned, iconOnly = pinned) }
        } else {
            null
        }
        return Dataset.Builder().apply {
            put(form, { null }, presentation, chip)
            setAuthentication(sender)
        }.build()
    }

    /** Starts [AutofillActivity] for this form. */
    fun sender(context: Context, form: Form, autoFill: Boolean): IntentSender {
        val intent = AutofillActivity.intent(context, form, autoFill)
        return activitySender(context, requestCodes.getAndIncrement(), intent, PendingIntent.FLAG_MUTABLE)
    }

    /**
     * Asks the system to offer saving what is typed into the password field. The never-save list
     * blocks only NEW logins, so an update is still offered there: [neverAsk] only when nothing
     * could be updated (locked, where an update can't be told from a new login, or no login for
     * the page) and the page is on the list ([NeverSave.hinted]); otherwise the save request
     * decides with the library (`saveOfferOn`).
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
     * The first screen of a two-step sign-in (a username, no password): nothing to save yet, but
     * the system keeps this screen (`FLAG_DELAY_SAVE`, Android 10+) and hands it to the password
     * screen's save request with its own (`SaveRequest.fillContexts`), where the username is
     * taken from it ([Form.earlierUsername]).
     */
    private fun heldUsername(form: Form): SaveInfo? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || !form.isUsernameOnly) return null
        return SaveInfo.Builder(SaveInfo.SAVE_DATA_TYPE_USERNAME, form.usernameIds.toTypedArray())
            .setFlags(SaveInfo.FLAG_DELAY_SAVE)
            .build()
    }

    /**
     * Whether new logins here are not to be offered (an update still is): the page is on the
     * never-save list ([NeverSave.hinted]) or the app is excluded from saving
     * ([ExcludedApps.Part.Save]). By the hints, so it works while locked.
     */
    fun neverAsk(form: Form): Boolean =
        NeverSave.hinted(form.pages) || ExcludedApps.isExcluded(form.packageName, ExcludedApps.Part.Save)

    /**
     * Sets what [saveInfo] gives on [response]; a held username screen is also marked in the
     * response's client state ([HELD_USERNAME]), which the next screen's requests carry.
     */
    fun setSave(response: FillResponse.Builder, form: Form, neverAsk: Boolean) {
        val info = saveInfo(form, neverAsk) ?: return
        response.setSaveInfo(info)
        if (form.passwordIds.isEmpty()) response.setClientState(Bundle().apply { putBoolean(HELD_USERNAME, true) })
    }

    /** Client state: the response's screen was a username held for the next screen's save. */
    const val HELD_USERNAME = "keycove.held_username"

    /** What a picked login fills, returned from [AutofillActivity]. For a code field, its one-time code. */
    fun picked(context: Context, form: Form, item: Item): Dataset {
        val presentation = presentation(context, item.title, item.subtitle, R.drawable.ic_inline)
        if (form.isCodeOnly) {
            val code = fillOneTimeCode(item.id)
            return Dataset.Builder().apply {
                put(form, { slot -> if (slot == Slot.Code) code?.let(AutofillValue::forText) else null }, presentation, null)
            }.build()
        }
        val filled = credentials(item.id, true)
        return Dataset.Builder().apply {
            put(form, loginValues(filled), presentation, null)
        }.build()
    }

    /** The whole offer for an unlocked vault. */
    fun response(context: Context, form: Form, matches: List<Item>, inlineRequest: InlineSuggestionsRequest?): FillResponse? {
        val inline = Inline(inlineRequest)
        val builder = FillResponse.Builder()
        // Nothing saved for this page: no "Search Keycove" in the keyboard or under the field on
        // every form of the web; only the offer to save what gets typed.
        if (matches.isEmpty()) {
            val neverAsk = neverAsk(form)
            if (saveInfo(form, neverAsk) == null) return null
            setSave(builder, form, neverAsk)
            return builder.build()
        }
        // The keyboard shows only its own few inline chips (and reserves one for "search"), but the
        // dropdown can list many, so every matching account is here to pick from.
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
        setSave(builder, form, neverAsk = matches.isEmpty() && neverAsk(form))
        return builder.build()
    }
}

/**
 * An IntentSender the system starts for us (unlock-and-fill, save). From Android 14 the
 * system only starts it while Keycove is in the background if Keycove, which made it,
 * says so: the form's app may already be gone (a save after "Sign in").
 */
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
