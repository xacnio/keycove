package dev.xacnio.keycove.accessibility

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.ui.graphics.toArgb
import androidx.core.content.res.ResourcesCompat
import dev.xacnio.keycove.R
import dev.xacnio.keycove.ui.tileHue
import uniffi.keycove_mobile.Item
import java.util.Locale

/**
 * The small list by the floating button: a few logins for the form in front, one tap to type
 * the field's part of it. Plain views, as it lives in a window of the accessibility service.
 */
class EdgeList(private val context: Context) {
    class Row(val item: Item, val detail: String, val badge: String?)

    private val density = context.resources.displayMetrics.density
    private val regular: Typeface? = font(R.font.geist_regular)
    private val medium: Typeface? = font(R.font.geist_medium)
    private val semibold: Typeface? = font(R.font.geist_semibold)

    val width: Int get() = dp(288)

    /** The tab's size and corner radius, and the panel's: the panel morphs between the two. */
    val tabWidth: Int get() = dp(46)
    val tabRadius: Float get() = dp(32).toFloat()
    val panelRadius: Float get() = dp(24).toFloat()

    /**
     * The panel the tab opens into: flat against the right edge of the screen, its header in the
     * tab's colours at the tab's height, with the logo where the tab's logo was. [tabHeight] is
     * the tab's height in pixels; a tap on the header closes the panel.
     */
    fun build(
        heading: String,
        place: String?,
        rows: List<Row>,
        empty: String?,
        tabHeight: Int,
        onPick: (Item) -> Unit,
        onAll: () -> Unit,
        onClose: () -> Unit,
    ): View {
        val corner = dp(24).toFloat()
        val root = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = ViewGroup.LayoutParams(width, ViewGroup.LayoutParams.WRAP_CONTENT)
            background = GradientDrawable().apply {
                setColor(0xFF161621.toInt())
                // Rounded only on the left: the right side lies on the screen edge, like the tab.
                cornerRadii = floatArrayOf(corner, corner, 0f, 0f, 0f, 0f, corner, corner)
                // An outline, not a shadow: the panel grows out of the tab with a circular reveal,
                // which a shadow would not follow.
                setStroke(dp(1), 0x2EFFFFFF)
            }
            clipToOutline = true
        }
        root.addView(LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(dev.xacnio.keycove.Look.accent.toArgb(), dev.xacnio.keycove.Look.accentEnd.toArgb()))
            setPadding(dp(18), 0, 0, 0)
            setOnClickListener { onClose() }
            contentDescription = context.getString(R.string.close)
            addView(LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                addView(text(heading.uppercase(Locale.getDefault()), 12f, 0xFFFFFFFF.toInt(), semibold).apply { letterSpacing = 0.08f })
                if (!place.isNullOrBlank()) {
                    addView(text(place, 13f, 0xCCFFFFFF.toInt(), regular).apply { setPadding(0, dp(4), 0, 0) })
                }
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            // Where the tab's logo is: 11dp into a 46dp tab, 28dp wide .
            addView(android.widget.ImageView(context).apply {
                setImageResource(R.drawable.ic_logo)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }, LinearLayout.LayoutParams(dp(28), dp(28)).apply {
                marginStart = dp(12)
                marginEnd = dp(46 - 11 - 28)
            })
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, tabHeight))
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(6), dp(6), dp(6), dp(6))
            tag = BODY
        }
        root.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        if (rows.isEmpty() && empty != null) {
            body.addView(text(empty, 13f, 0xFFACACC0.toInt(), regular).apply {
                setPadding(dp(10), dp(6), dp(10), dp(10))
                maxLines = 3
            })
        } else {
            val listContent = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
            rows.forEach { row -> listContent.addView(rowView(row) { onPick(row.item) }) }
            // Cap the height so a long list scrolls instead of growing down the whole screen;
            // a short list still wraps to its own size.
            val maxHeight = dp(296)
            val scroll = object : android.widget.ScrollView(context) {
                override fun onMeasure(widthSpec: Int, heightSpec: Int) {
                    super.onMeasure(widthSpec, View.MeasureSpec.makeMeasureSpec(maxHeight, View.MeasureSpec.AT_MOST))
                }
            }.apply {
                isVerticalScrollBarEnabled = false
                overScrollMode = View.OVER_SCROLL_NEVER
                isFillViewport = true
                addView(listContent, android.widget.FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            body.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        body.addView(View(context).apply { setBackgroundColor(0xFF282838.toInt()) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
            topMargin = dp(4)
            bottomMargin = dp(4)
            marginStart = dp(8)
            marginEnd = dp(8)
        })
        body.addView(text(context.getString(R.string.edge_all), 14f, 0xFFB0A6FF.toInt(), medium).apply {
            setPadding(dp(12), dp(10), dp(12), dp(10))
            background = ripple()
            setOnClickListener { onAll() }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return root
    }

    private fun rowView(row: Row, onClick: () -> Unit): View = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(8), dp(6), dp(8), dp(6))
        background = ripple()
        setOnClickListener { onClick() }
        contentDescription = listOf(row.item.title, row.item.subtitle).filter { it.isNotBlank() }.joinToString(", ")
        val hue = tileHue(row.item.kind, row.item.title).toArgb()
        addView(text(row.item.title.trim().firstOrNull()?.toString()?.uppercase(Locale.getDefault()) ?: "?", 14f, 0xFFFFFFFF.toInt(), semibold).apply {
            gravity = Gravity.CENTER
            background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(hue, (hue and 0x00FFFFFF) or 0xA6000000.toInt())).apply {
                cornerRadius = dp(9).toFloat()
            }
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, LinearLayout.LayoutParams(dp(30), dp(30)))
        addView(LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(text(row.item.title.ifBlank { "—" }, 15f, 0xFFF0F0F5.toInt(), medium), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                row.badge?.let { badge ->
                    addView(text(badge, 10f, 0xFFB0A6FF.toInt(), semibold).apply {
                        setPadding(dp(6), dp(2), dp(6), dp(2))
                        background = GradientDrawable().apply {
                            setColor(dev.xacnio.keycove.Look.accent.copy(alpha = 0.2f).toArgb())
                            cornerRadius = dp(8).toFloat()
                        }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(6) })
                }
            })
            if (row.detail.isNotBlank()) addView(text(row.detail, 13f, 0xFF8E8EA6.toInt(), regular))
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(12) })
    }

    private fun text(value: String, size: Float, color: Int, face: Typeface?) = TextView(context).apply {
        text = value
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        setTextColor(color)
        typeface = face
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        includeFontPadding = false
        setLineSpacing(dp(2).toFloat(), 1f)
    }

    private fun ripple() = RippleDrawable(
        ColorStateList.valueOf(0x22FFFFFF),
        null,
        GradientDrawable().apply {
            setColor(0xFFFFFFFF.toInt())
            cornerRadius = dp(14).toFloat()
        },
    )

    private fun font(id: Int): Typeface? = try {
        ResourcesCompat.getFont(context, id)
    } catch (_: Exception) {
        null
    }

    fun dp(value: Int) = (value * density).toInt()

    companion object {
        /** Tag of the panel's list part, faded in once the panel has grown. */
        const val BODY = "body"
    }
}
