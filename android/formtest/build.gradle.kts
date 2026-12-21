// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

// Sign-in form for testing autofill. Never shipped.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "dev.xacnio.keycove.formtest"
    compileSdk = 35
    defaultConfig {
        applicationId = "dev.xacnio.keycove.formtest"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "1"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
