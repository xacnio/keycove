package dev.xacnio.keycove.sync

import androidx.annotation.StringRes
import dev.xacnio.keycove.R
import uniffi.keycove_mobile.RemoteStore
import uniffi.keycove_mobile.SyncProvider

/** A place a vault syncs through (docs/sync.md); [id] is what the prefs and the other apps know it by. */
enum class Provider(val id: String, @StringRes val label: Int, val sync: SyncProvider) {
    Google("google", R.string.cloud_provider_google, SyncProvider.GOOGLE),
    ICloud("icloud", R.string.cloud_provider_icloud, SyncProvider.I_CLOUD);

    companion object {
        fun of(id: String?): Provider? = entries.firstOrNull { it.id == id }

        /** The provider the Rust side names. */
        fun from(provider: SyncProvider): Provider = when (provider) {
            SyncProvider.GOOGLE -> Google
            SyncProvider.I_CLOUD -> ICloud
        }
    }
}

/**
 * An account signed in to: a store from `keycove-mobile` and its provider, known here so the
 * screens never ask the store (that goes through its lock, held while it talks to the network).
 * [tokens] hands Google's access tokens to it.
 */
class Account internal constructor(val store: RemoteStore, val provider: Provider, internal val tokens: PlayTokens? = null)
