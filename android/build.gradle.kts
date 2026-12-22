// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

plugins {
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
}

// One version for the phone and watch apps, from version.properties. The code leaves 90 steps below
// each release for prereleases: 1.2.3 -> 1_020_390.
val keycoveVersionName: String = java.util.Properties().run {
    rootDir.resolve("version.properties").reader().use { load(it) }
    getProperty("versionName")?.trim().orEmpty()
}
val keycoveVersionCode: Int = run {
    val parts = Regex("""(\d+)\.(\d+)\.(\d+)""").matchEntire(keycoveVersionName)?.destructured?.toList()?.map { it.toInt() }
        ?: error("version.properties: versionName must be MAJOR.MINOR.PATCH, not \"$keycoveVersionName\"")
    val (major, minor, patch) = parts
    require(minor < 100 && patch < 100) { "version.properties: minor and patch must be below 100" }
    major * 1_000_000 + minor * 10_000 + patch * 100 + 90
}
extra["keycoveVersionName"] = keycoveVersionName
extra["keycoveVersionCode"] = keycoveVersionCode
