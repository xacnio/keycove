// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove

import android.app.Application
import java.util.Locale

class KeycoveApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Problems.init(this)
        uniffi.keycove_mobile.start(Profiles.init(this), Locale.getDefault().language)
        // An import cut short may have left its plaintext copy.
        dev.xacnio.keycove.ui.settings.clearImports(this)
        Session.init(this)
        Renewals.init(this)
        Shortcuts.publish(this)
    }
}
