// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

package dev.xacnio.keycove.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.xacnio.keycove.R
import dev.xacnio.keycove.autofill.FillCheck
import uniffi.keycove_mobile.Item

/** Asked before [item] goes to a place Keycove only guessed: who really asks for it ([FillCheck]). */
@Composable
fun FillQuestion(question: FillCheck.Question, item: Item, onFill: () -> Unit, onCancel: () -> Unit) {
    BackHandler(onBack = onCancel)
    Column(
        Modifier
            .fillMaxSize()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(stringResource(R.string.fill_ask_title), style = MaterialTheme.typography.titleLarge)
        Panel {
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Fact(stringResource(R.string.fill_ask_login), listOf(item.title, item.subtitle).filter(String::isNotBlank))
                question.site?.let { Fact(stringResource(R.string.fill_ask_site), listOf(it)) }
                Fact(stringResource(R.string.fill_ask_app), listOf(question.appName, question.packageName).distinct())
            }
        }
        Text(
            when (question.why) {
                FillCheck.Why.App -> stringResource(R.string.fill_ask_why_app)
                FillCheck.Why.Claim -> stringResource(R.string.fill_ask_why_claim, question.appName)
                FillCheck.Why.WebPage -> stringResource(R.string.fill_ask_why_web_page, question.appName)
                FillCheck.Why.Frame -> stringResource(R.string.fill_ask_why_frame)
                FillCheck.Why.Code -> stringResource(R.string.fill_ask_why_code, question.site.orEmpty())
                FillCheck.Why.Scheme -> stringResource(R.string.fill_ask_why_scheme)
            },
            color = Palette.Dim,
            style = MaterialTheme.typography.bodyMedium,
        )
        PrimaryButton(stringResource(R.string.fill_ask_yes), onFill, Modifier.fillMaxWidth())
        QuietButton(stringResource(R.string.cancel), onCancel, Modifier.fillMaxWidth(), color = Palette.Dim)
    }
}

/** Before an app's new password replaces the one of a login that isn't linked to it. */
@Composable
fun UpdateQuestion(title: String, appName: String, packageName: String, onUpdate: () -> Unit, onCancel: () -> Unit) {
    BackHandler(onBack = onCancel)
    Column(
        Modifier
            .fillMaxSize()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(stringResource(R.string.update_password_q), style = MaterialTheme.typography.titleLarge)
        Panel {
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Fact(stringResource(R.string.fill_ask_login), listOf(title))
                Fact(stringResource(R.string.fill_ask_app), listOf(appName, packageName).distinct())
            }
        }
        Text(stringResource(R.string.update_ask_why_app), color = Palette.Dim, style = MaterialTheme.typography.bodyMedium)
        PrimaryButton(stringResource(R.string.update), onUpdate, Modifier.fillMaxWidth())
        QuietButton(stringResource(R.string.cancel), onCancel, Modifier.fillMaxWidth(), color = Palette.Dim)
    }
}

@Composable
private fun Fact(label: String, lines: List<String>) {
    Column {
        Text(label, color = Palette.Mute, style = MaterialTheme.typography.labelMedium)
        lines.forEachIndexed { index, line ->
            Text(line, color = if (index == 0) Palette.Text else Palette.Dim, style = if (index == 0) MaterialTheme.typography.titleSmall else MaterialTheme.typography.bodySmall)
        }
    }
}
