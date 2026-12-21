// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.sync

import androidx.annotation.StringRes
import dev.xacnio.keycove.R
import uniffi.keycove_mobile.RemoteStore
import uniffi.keycove_mobile.SyncProvider

/** [id] is the persisted name shared with the other apps. */
enum class Provider(val id: String, @StringRes val label: Int, val sync: SyncProvider) {
    Google("google", R.string.cloud_provider_google, SyncProvider.GOOGLE),
    ICloud("icloud", R.string.cloud_provider_icloud, SyncProvider.I_CLOUD);

    companion object {
        fun of(id: String?): Provider? = entries.firstOrNull { it.id == id }

        fun from(provider: SyncProvider): Provider = when (provider) {
            SyncProvider.GOOGLE -> Google
            SyncProvider.I_CLOUD -> ICloud
        }
    }
}

/** Provider kept here so screens never ask the store, whose lock is held during network calls. */
class Account internal constructor(val store: RemoteStore, val provider: Provider, internal val tokens: PlayTokens? = null)
