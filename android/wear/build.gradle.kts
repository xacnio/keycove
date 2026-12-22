// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Wear OS app. Same application id and signing key as the phone app: the Data Layer requires it.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.xacnio.keycove.wear"
    compileSdk = 36

    defaultConfig {
        applicationId = "dev.xacnio.keycove"
        // Wear OS 3.
        minSdk = 30
        targetSdk = 36
        // The phone's code + 1: both share the application id, and Play needs each apk's code unique.
        versionCode = (rootProject.extra["keycoveVersionCode"] as Int) + 1
        versionName = rootProject.extra["keycoveVersionName"] as String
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
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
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
    }
}

dependencies {
    implementation("androidx.wear.compose:compose-material:1.4.0")
    implementation("androidx.wear.compose:compose-foundation:1.4.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("com.google.android.gms:play-services-wearable:18.2.0")
    testImplementation("junit:junit:4.13.2")
}
