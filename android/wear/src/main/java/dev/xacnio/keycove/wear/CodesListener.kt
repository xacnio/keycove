// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.wear

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService

/** Message paths shared with the phone app (WatchSync). */
const val CODES_PATH = "/keycove/codes"
const val CLEAR_PATH = "/keycove/clear"
const val ICONS_PATH = "/keycove/icons"
const val REQUEST_PATH = "/keycove/request"

/** Receives codes and icons from the phone, even while the app is closed. */
class CodesListener : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        CodeStore.load(this)
        when (event.path) {
            CODES_PATH -> CodeStore.save(this, String(event.data, Charsets.UTF_8))
            CLEAR_PATH -> CodeStore.save(this, null)
            ICONS_PATH -> CodeStore.saveIcons(this, String(event.data, Charsets.UTF_8))
        }
    }
}
