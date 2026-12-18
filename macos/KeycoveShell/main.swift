// Never shipped. This target exists so Xcode makes the Mac app's provisioning profile (its App ID,
// team, App Group and AutoFill entitlement); scripts/macos-app.sh embeds that profile in the Rust app, Keycove.app,
// and signs it with the same entitlements. macOS lists an AutoFill extension in System Settings
// only when the app around it carries them.
print("Keycove")
