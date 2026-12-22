// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import org.gradle.internal.os.OperatingSystem
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

/** Env var, then local.properties, then the workspace .env; empty if unset. */
fun buildSetting(name: String): String {
    System.getenv(name)?.takeIf { it.isNotBlank() }?.let { return it.trim() }
    for (file in listOf(rootDir.resolve("local.properties"), rootDir.parentFile.resolve(".env"))) {
        if (!file.isFile) continue
        val properties = Properties()
        file.reader().use { properties.load(it) }
        properties.getProperty(name)?.trim()?.removeSurrounding("\"")?.takeIf { it.isNotEmpty() }?.let { return it }
    }
    return ""
}

val abiSplits = providers.gradleProperty("keycove.abiSplits").isPresent

android {
    namespace = "dev.xacnio.keycove"
    compileSdk = 36
    ndkVersion = "27.0.12077973"

    defaultConfig {
        applicationId = "dev.xacnio.keycove"
        // Autofill framework needs API 26.
        minSdk = 26
        targetSdk = 36
        versionCode = rootProject.extra["keycoveVersionCode"] as Int
        versionName = rootProject.extra["keycoveVersionName"] as String
        // Only the ABIs the Rust core is built for (cargoAndroid): libraries bring more (JNA's
        // jnidispatch). Splitting (below) does the same per apk, and Gradle refuses both at once.
        if (!abiSplits) {
            ndk {
                abiFilters += listOf("arm64-v8a", "x86_64")
            }
        }
    }

    // A release key from KEYCOVE_ANDROID_KEYSTORE (a .jks path) and its passwords, as CI sets them;
    // without it the release is debug-signed. The phone and watch apps must share it.
    signingConfigs {
        val keystore = System.getenv("KEYCOVE_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }?.let { file(it) }
        if (keystore != null && keystore.isFile) {
            create("release") {
                storeFile = keystore
                storePassword = System.getenv("KEYCOVE_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KEYCOVE_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("KEYCOVE_ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    // github: the apk on GitHub Releases, which updates itself (Updates.kt). play: Google Play, which
    // updates it and forbids REQUEST_INSTALL_PACKAGES, so the updater's manifest lives in src/github.
    flavorDimensions += "store"
    productFlavors {
        create("github") {
            dimension = "store"
            buildConfigField("boolean", "SELF_UPDATE", "true")
        }
        create("play") {
            dimension = "store"
            buildConfigField("boolean", "SELF_UPDATE", "false")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    // -Pkeycove.abiSplits (the release workflow's GitHub apks): one apk per ABI, about half the size of
    // one with both. Local builds keep the single apk; Play's bundle, built without it, Play splits itself.
    splits {
        abi {
            isEnable = abiSplits
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.fragment:fragment-ktx:1.8.5")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-process:2.8.7")
    implementation("androidx.biometric:biometric:1.1.0")
    implementation("androidx.autofill:autofill:1.1.0")
    // Passkey provider (Android 14+).
    implementation("androidx.credentials:credentials:1.5.0")
    implementation("com.google.android.gms:play-services-auth:21.3.0")
    // Wear OS one-time codes.
    implementation("com.google.android.gms:play-services-wearable:18.2.0")
    // Apple sign-in for iCloud sync.
    implementation("androidx.browser:browser:1.8.0")
    // Floating bar blur (Android 12+). 1.5.x still builds on Compose 1.7.
    implementation("dev.chrisbanes.haze:haze:1.5.4")
    implementation("net.java.dev.jna:jna:5.15.0@aar")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
}

val repoRoot: File = rootDir.parentFile
val cargo = if (OperatingSystem.current().isWindows) "cargo.exe" else "cargo"
val hostLibrary = when {
    OperatingSystem.current().isWindows -> "keycove_mobile.dll"
    OperatingSystem.current().isMacOsX -> "libkeycove_mobile.dylib"
    else -> "libkeycove_mobile.so"
}
val rustSources = fileTree(repoRoot.resolve("crates")) { include("**/*.rs", "**/Cargo.toml") }

val cargoAndroid by tasks.registering(Exec::class) {
    description = "Builds libkeycove_mobile.so for the phone ABIs"
    workingDir = repoRoot
    inputs.files(rustSources)
    // build.rs embeds the CloudKit token from .env or the environment; without it iCloud is hidden.
    inputs.files(listOf(repoRoot.resolve(".env")).filter { it.isFile })
    inputs.property("cloudKit", listOf("KEYCOVE_CLOUDKIT_API_TOKEN", "KEYCOVE_CLOUDKIT_ENV").joinToString("\n") { buildSetting(it) })
    outputs.dir("src/main/jniLibs")
    doFirst {
        environment("ANDROID_HOME", android.sdkDirectory.path)
        environment("ANDROID_NDK_HOME", android.ndkDirectory.path)
        // build.rs doesn't read local.properties.
        for (name in listOf("KEYCOVE_CLOUDKIT_API_TOKEN", "KEYCOVE_CLOUDKIT_ENV")) {
            buildSetting(name).takeIf { it.isNotEmpty() }?.let { environment(name, it) }
        }
    }
    commandLine(
        cargo, "ndk", "-t", "arm64-v8a", "-t", "x86_64", "--platform", "26",
        "-o", "android/app/src/main/jniLibs", "build", "--release", "-p", "keycove-mobile", "--lib",
    )
}

val cargoHost by tasks.registering(Exec::class) {
    description = "Builds keycove-mobile for this computer, to read its interface"
    workingDir = repoRoot
    inputs.files(rustSources)
    outputs.file(repoRoot.resolve("target/debug/$hostLibrary"))
    commandLine(cargo, "build", "-p", "keycove-mobile", "--lib")
}

val kotlinBindings by tasks.registering(Exec::class) {
    description = "Writes the Kotlin side of keycove-mobile"
    dependsOn(cargoHost)
    workingDir = repoRoot
    inputs.file(repoRoot.resolve("target/debug/$hostLibrary"))
    outputs.dir("src/main/java/uniffi")
    commandLine(
        cargo, "run", "-q", "-p", "keycove-mobile", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", "target/debug/$hostLibrary", "--language", "kotlin",
        "--out-dir", "android/app/src/main/java", "--no-format",
    )
}

tasks.named("preBuild") {
    if (!project.hasProperty("skipCargo")) {
        dependsOn(cargoAndroid, kotlinBindings)
    }
}
