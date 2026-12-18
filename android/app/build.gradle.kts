import org.gradle.internal.os.OperatingSystem
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

/**
 * A build setting kept out of git: the environment, then `local.properties`, then the workspace's
 * `.env` (`KEY=value` lines); empty when none has it.
 */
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

android {
    namespace = "dev.xacnio.keycove"
    compileSdk = 35
    ndkVersion = "27.0.12077973"

    defaultConfig {
        applicationId = "dev.xacnio.keycove"
        // The autofill framework arrived in Android 8.
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    buildTypes {
        release {
            // Signed with the debug key unless a release key is set up: a release build to try on
            // a phone (debug builds of Compose are much slower) installs over the debug one.
            signingConfig = signingConfigs.getByName("debug")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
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
    // Keycove as a passkey provider (Credential Manager, Android 14+).
    implementation("androidx.credentials:credentials:1.5.0")
    implementation("com.google.android.gms:play-services-auth:21.3.0")
    // The one-time codes on a paired Wear OS watch (WatchSync, the wear module).
    implementation("com.google.android.gms:play-services-wearable:18.2.0")
    // The Apple sign-in page for iCloud sync, in a Custom Tab.
    implementation("androidx.browser:browser:1.8.0")
    // Blurs what scrolls under the floating bar (Android 12+); 1.5.x still builds on Compose 1.7.
    implementation("dev.chrisbanes.haze:haze:1.5.4")
    implementation("net.java.dev.jna:jna:5.15.0@aar")
    implementation("com.google.zxing:core:3.5.3")
}

// ---- The Rust vault (crates/keycove-mobile) ----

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
    // keycove-drive's build.rs embeds the CloudKit API token (iCloud sync, docs/sync.md) from the
    // workspace `.env` or the environment; without one iCloud is not offered.
    inputs.files(listOf(repoRoot.resolve(".env")).filter { it.isFile })
    inputs.property("cloudKit", listOf("KEYCOVE_CLOUDKIT_API_TOKEN", "KEYCOVE_CLOUDKIT_ENV").joinToString("\n") { buildSetting(it) })
    outputs.dir("src/main/jniLibs")
    doFirst {
        environment("ANDROID_HOME", android.sdkDirectory.path)
        environment("ANDROID_NDK_HOME", android.ndkDirectory.path)
        // Also from local.properties, which build.rs doesn't read.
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
