// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Bundle
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/**
 * Store screenshots, debug builds only: `keycove-demo://watch?lang=en|tr` fills the watch with
 * sample codes and icons, as the phone would send them, and opens the app;
 * `keycove-demo://watch?lang=none` empties it. No real brands: these images go on store pages.
 */
class StoreDemoActivity : Activity() {
    private class Sample(val title: String, val icon: Int, val secret: String)

    /** By title, as the phone sorts them. */
    private val english = listOf(
        Sample("Bank", R.drawable.demo_bank, "JBSWY3DPEHPK3PXQ"),
        Sample("Cloud", R.drawable.demo_cloud, "MFRGGZDFMZTWQ2LKNNWG23TP"),
        Sample("Forum", R.drawable.demo_forum, "OBQXG43XN5ZGIZLSMVZXG4Q"),
        Sample("Games", R.drawable.demo_games, "KRUGS4ZANFZSAYJAORSXG5A"),
        Sample("Mail", R.drawable.demo_mail, "GEZDGNBVGY3TQOJQGEZDGNBV"),
        Sample("Work", R.drawable.demo_work, "KRSXG5DSNFXGOIDB"),
    )
    private val turkish = listOf(
        Sample("Banka", R.drawable.demo_bank, "JBSWY3DPEHPK3PXQ"),
        Sample("Bulut", R.drawable.demo_cloud, "MFRGGZDFMZTWQ2LKNNWG23TP"),
        Sample("Forum", R.drawable.demo_forum, "OBQXG43XN5ZGIZLSMVZXG4Q"),
        Sample("İş", R.drawable.demo_work, "KRSXG5DSNFXGOIDB"),
        Sample("Oyun", R.drawable.demo_games, "KRUGS4ZANFZSAYJAORSXG5A"),
        Sample("Posta", R.drawable.demo_mail, "GEZDGNBVGY3TQOJQGEZDGNBV"),
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CodeStore.save(applicationContext, null)
        when (intent.data?.getQueryParameter("lang")) {
            "none" -> Unit
            "tr" -> fill(turkish, "deniz.ornek@example.com")
            else -> fill(english, "alex.sample@example.com")
        }
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
        finish()
    }

    private fun fill(samples: List<Sample>, account: String) {
        val codes = JSONArray()
        val icons = JSONObject()
        val looks = JSONObject()
        samples.forEach {
            codes.put(
                JSONObject()
                    .put("id", it.title)
                    .put("title", it.title)
                    .put("account", account)
                    .put("secret", it.secret)
                    .put("algorithm", "SHA1")
                    .put("digits", 6)
                    .put("period", 30),
            )
            icons.put(it.title, png(it.icon))
            looks.put(it.title, "full")
        }
        CodeStore.save(applicationContext, codes.toString())
        CodeStore.saveIcons(applicationContext, JSONObject().put("set", "demo").put("icons", icons).put("looks", looks).toString())
    }

    private fun png(icon: Int): String {
        val bitmap = Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888)
        getDrawable(icon)?.apply { setBounds(0, 0, 96, 96) }?.draw(Canvas(bitmap))
        val out = ByteArrayOutputStream()
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
        return Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
    }
}
