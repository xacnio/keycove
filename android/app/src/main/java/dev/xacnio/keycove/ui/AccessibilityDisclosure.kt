// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.Features
import dev.xacnio.keycove.R

/**
 * Entry to the accessibility settings behind Play's prominent disclosure. Skipped while the service
 * is on or once agreed to ([Features.A11Y_DISCLOSURE_VERSION]). All such entry points go through it.
 */
@Composable
fun rememberAccessibilitySetup(): () -> Unit {
    val context = LocalContext.current
    var asking by remember { mutableStateOf(false) }
    if (asking) {
        AccessibilityDisclosureDialog(
            onAgree = {
                asking = false
                Features.accessibilityDisclosureAccepted = true
                Features.openAccessibilitySettings(context)
            },
            onDismiss = { asking = false },
        )
    }
    val current by rememberUpdatedState(context)
    return remember {
        {
            if (Features.accessibilityOn(current) || Features.accessibilityDisclosureAccepted) {
                Features.openAccessibilitySettings(current)
            } else {
                asking = true
            }
        }
    }
}

/** "Not now", back or tap outside only closes: nothing is opened or saved. */
@Composable
fun AccessibilityDisclosureDialog(onAgree: () -> Unit, onDismiss: () -> Unit) {
    GlassAlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.Surface,
        title = { Text(stringResource(R.string.a11y_disclosure_title)) },
        text = {
            Column(Modifier.heightIn(max = 420.dp).verticalScroll(rememberScrollState())) {
                Text(stringResource(R.string.a11y_disclosure_text), color = Palette.Text, style = MaterialTheme.typography.bodyMedium)
            }
        },
        confirmButton = { QuietButton(stringResource(R.string.a11y_disclosure_agree), onAgree) },
        dismissButton = { QuietButton(stringResource(R.string.onboard_not_now), onDismiss, color = Palette.Dim) },
    )
}
