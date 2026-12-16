package app.keycove.accessibility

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
import app.keycove.R
import app.keycove.ui.tileHue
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

    val width: Int get() = dp(272)

    fun build(heading: String, place: String?, rows: List<Row>, empty: String?, onPick: (Item) -> Unit, onAll: () -> Unit): View {
        val root = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = ViewGroup.LayoutParams(width, ViewGroup.LayoutParams.WRAP_CONTENT)
            background = GradientDrawable().apply {
                setColor(0xFF161621.toInt())
                cornerRadius = dp(20).toFloat()
                setStroke(dp(1), 0x33FFFFFF)
            }
            elevation = dp(12).toFloat()
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        root.addView(LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(10), dp(6), dp(10), dp(6))
            addView(text(heading.uppercase(Locale.getDefault()), 11f, 0xFFB0A6FF.toInt(), semibold).apply { letterSpacing = 0.08f })
            if (!place.isNullOrBlank()) {
                addView(
                    text(place, 12f, 0xFF77778E.toInt(), regular).apply { gravity = Gravity.END },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(8) },
                )
            }
        })
        if (rows.isEmpty() && empty != null) {
            root.addView(text(empty, 13f, 0xFFACACC0.toInt(), regular).apply {
                setPadding(dp(10), dp(6), dp(10), dp(10))
                maxLines = 3
            })
        }
        rows.forEach { row -> root.addView(rowView(row) { onPick(row.item) }) }
        root.addView(View(context).apply { setBackgroundColor(0xFF282838.toInt()) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
            topMargin = dp(4)
            bottomMargin = dp(4)
            marginStart = dp(8)
            marginEnd = dp(8)
        })
        root.addView(text(context.getString(R.string.edge_all), 14f, 0xFFB0A6FF.toInt(), medium).apply {
            setPadding(dp(12), dp(10), dp(12), dp(10))
            background = ripple()
            setOnClickListener { onAll() }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return root
    }

    private fun rowView(row: Row, onClick: () -> Unit): View = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(8), dp(8), dp(8), dp(8))
        background = ripple()
        setOnClickListener { onClick() }
        contentDescription = listOf(row.item.title, row.item.subtitle).filter { it.isNotBlank() }.joinToString(", ")
        val hue = tileHue(row.item.kind, row.item.title).toArgb()
        addView(text(row.item.title.trim().firstOrNull()?.toString()?.uppercase(Locale.getDefault()) ?: "?", 15f, 0xFFFFFFFF.toInt(), semibold).apply {
            gravity = Gravity.CENTER
            background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(hue, (hue and 0x00FFFFFF) or 0xA6000000.toInt())).apply {
                cornerRadius = dp(10).toFloat()
            }
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, LinearLayout.LayoutParams(dp(34), dp(34)))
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
                            setColor(0x337262FF)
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
}
