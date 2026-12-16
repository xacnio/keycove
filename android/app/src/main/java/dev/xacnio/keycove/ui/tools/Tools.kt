package dev.xacnio.keycove.ui.tools

import androidx.compose.runtime.Composable
import dev.xacnio.keycove.ui.FormScreen

/** The security check: weak, reused, old, breached passwords; logins without 2FA. */
@Composable
fun AuditScreen(onBack: () -> Unit, onOpen: (String) -> Unit) = FormScreen("Audit", onBack) {}

/** The protected section: unlock it, lock it, set it up, change or remove its password. */
@Composable
fun SectionScreen(onBack: () -> Unit, onOpen: (String) -> Unit) = FormScreen("Protected", onBack) {}

/** The password generator on its own, like the desktop's. */
@Composable
fun GeneratorScreen(onBack: () -> Unit) = FormScreen("Generator", onBack) {}
