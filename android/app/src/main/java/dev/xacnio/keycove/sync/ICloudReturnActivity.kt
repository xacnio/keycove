// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.sync

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import dev.xacnio.keycove.MainActivity
import uniffi.keycove_mobile.cloudkitDeliver

/**
 * Apple's iCloud sign-in returns here as `cloudkit-icloud.dev.xacnio.keycove://`. The link only
 * counts while a sign-in waits for it; then Keycove comes back over the browser tab.
 */
class ICloudReturnActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val link = intent?.dataString
        if (savedInstanceState == null && link != null && cloudkitDeliver(link)) {
            startActivity(
                Intent(this, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            )
        }
        finish()
    }
}
