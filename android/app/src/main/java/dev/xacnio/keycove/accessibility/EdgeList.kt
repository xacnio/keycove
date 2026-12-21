// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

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
import dev.xacnio.keycove.ui.tileColor
import uniffi.keycove_mobile.Item
import java.util.Locale

/** Login list by the floating button. Plain views: it lives in an accessibility service window. */
class EdgeList(private val context: Context) {
    class Row(val item: Item, val detail: String, val badge: String?)

    private val density = context.resources.displayMetrics.density
    private val regular: Typeface? = font(R.font.geist_regular)
    private val medium: Typeface? = font(R.font.geist_medium)
    private val semibold: Typeface? = font(R.font.geist_semibold)

    val width: Int get() = dp(288)

    /** The panel morphs between the tab's size and its own. */
    val tabWidth: Int get() = dp(46)
    val tabRadius: Float get() = dp(32).toFloat()
    val panelRadius: Float get() = dp(24).toFloat()

    /** [tabHeight] in px. The header matches the tab so the panel appears to grow out of it. */
    fun build(
        heading: String,
        place: String?,
        rows: List<Row>,
        empty: String?,
        tabHeight: Int,
        onPick: (Item) -> Unit,
        onAll: () -> Unit,
        onClose: () -> Unit,
        addLabel: String? = null,
        onAdd: (() -> Unit)? = null,
    ): View {
        val corner = dp(24).toFloat()
        val root = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = ViewGroup.LayoutParams(width, ViewGroup.LayoutParams.WRAP_CONTENT)
            background = GradientDrawable().apply {
                setColor(0xFF161621.toInt())
                cornerRadii = floatArrayOf(corner, corner, 0f, 0f, 0f, 0f, corner, corner)
                // Stroke, not shadow: a shadow wouldn't follow the circular reveal.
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
            // Aligned with the tab's logo.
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
        if (addLabel != null && onAdd != null) {
            body.addView(LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(10), dp(8), dp(12), dp(8))
                background = ripple()
                setOnClickListener { onAdd() }
                contentDescription = addLabel
                addView(android.widget.ImageView(context).apply {
                    setImageResource(R.drawable.ic_edge_add)
                    imageTintList = ColorStateList.valueOf(0xFFB0A6FF.toInt())
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }, LinearLayout.LayoutParams(dp(20), dp(20)))
                addView(text(addLabel, 14f, 0xFFB0A6FF.toInt(), medium).apply {
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(8) })
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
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
        addView(avatar(row.item), LinearLayout.LayoutParams(dp(30), dp(30)))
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

    /** Site icon, else the library's letter tile. */
    private fun avatar(item: Item): View {
        val radius = dp(9).toFloat()
        val bitmap = item.icon?.let(::decode)
        if (bitmap != null) {
            val look = lookOf(bitmap)
            return android.widget.ImageView(context).apply {
                setImageBitmap(bitmap)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                clipToOutline = true
                outlineProvider = object : android.view.ViewOutlineProvider() {
                    override fun getOutline(view: View, outline: android.graphics.Outline) {
                        outline.setRoundRect(0, 0, view.width, view.height, radius)
                    }
                }
                if (look == Look.Full) {
                    scaleType = android.widget.ImageView.ScaleType.CENTER_CROP
                } else {
                    scaleType = android.widget.ImageView.ScaleType.FIT_CENTER
                    setBackgroundColor(if (look == Look.Light) 0xFFE4E4E7.toInt() else 0xFF24243A.toInt())
                    val pad = dp(5)
                    setPadding(pad, pad, pad, pad)
                }
            }
        }
        val hue = tileColor(item.tileColor).toArgb()
        return text(item.initial ?: "?", 14f, 0xFFFFFFFF.toInt(), semibold).apply {
            gravity = Gravity.CENTER
            background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(hue, (hue and 0x00FFFFFF) or 0xA6000000.toInt())).apply {
                cornerRadius = radius
            }
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
    }

    private fun decode(base64: String): android.graphics.Bitmap? {
        icons.get(base64)?.let { return it }
        if (base64 in brokenIcons) return null
        val bitmap = try {
            val bytes = android.util.Base64.decode(base64.trim(), android.util.Base64.DEFAULT)
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (_: IllegalArgumentException) {
            null
        }
        if (bitmap == null) {
            brokenIcons += base64
            return null
        }
        icons.put(base64, bitmap)
        return bitmap
    }

    private enum class Look { Full, Light, Inset }

    /** As on desktop: opaque squares fill the tile, dark transparent logos get a light backing. */
    private fun lookOf(bitmap: android.graphics.Bitmap): Look {
        val width = bitmap.width
        val height = bitmap.height
        val pixels = IntArray(width * height)
        bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
        var weight = 0f
        var luminance = 0f
        var clear = 0
        for (pixel in pixels) {
            val alpha = (pixel ushr 24) / 255f
            if (alpha < 0.5f) clear++
            val r = ((pixel shr 16) and 0xFF) / 255f
            val g = ((pixel shr 8) and 0xFF) / 255f
            val b = (pixel and 0xFF) / 255f
            luminance += alpha * (0.2126f * r + 0.7152f * g + 0.0722f * b)
            weight += alpha
        }
        fun solid(x: Int, y: Int) = (pixels[y * width + x] ushr 24) >= 0xF0
        val count = pixels.size
        if (width == height && clear * 50 < count && solid(0, 0) && solid(width - 1, 0) && solid(0, height - 1) && solid(width - 1, height - 1)) {
            return Look.Full
        }
        val seeThrough = clear * 10 > count
        return if (seeThrough && weight > 0f && luminance / weight < 0.32f) Look.Light else Look.Inset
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
        /** Faded in once the panel has grown. */
        const val BODY = "body"

        private val icons = android.util.LruCache<String, android.graphics.Bitmap>(64)
        private val brokenIcons = java.util.Collections.synchronizedSet(HashSet<String>())
    }
}
