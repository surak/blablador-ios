plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    // Built-in skills, the same files bla reads (shared/skills/<name>/SKILL.md), as assets skills/<name>/SKILL.md.
    sourceSets["main"].assets.srcDir("../../shared/skills-assets")
    // The previews' page and libraries, the same files the Apple apps use.
    sourceSets["main"].assets.srcDir("../../shared/web")
    namespace = "de.fz_juelich.blablador"
    compileSdk { version = release(37) { minorApiLevel = 1 } }

    defaultConfig {
        applicationId = "de.fz_juelich.blablador"
        minSdk = 26
        targetSdk = 35
        versionCode = 95
        versionName = "4.0.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // Phones are ARM; leaving out x86 keeps ML Kit's native libraries small.
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Built unsigned: `make apk-release` signs it with the release key and its rotation from the old debug key.
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.isReturnDefaultValues = true }
    // Exact resolved versions in gradle.lockfile, so CI can check them against advisories.
    dependencies { dependencyLocking { lockAllConfigurations() } }
    buildFeatures { compose = true; buildConfig = true }
    packaging { resources.excludes += "/META-INF/{AL2.0,LGPL2.1}" }
}

// Android's internal test platform tooling (also the Unified Test Platform) and the lint tool are not part of the app; keep them out of
// gradle.lockfile so the advisory check sees only what ships.
configurations.configureEach {
    if (name.startsWith("_internal-") || name == "androidLintTool" || name == "unified-test-platform-gradle-work-action") resolutionStrategy.deactivateDependencyLocking()
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2026.12.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.security:security-crypto:1.1.0")

    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")

    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation(composeBom)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")
    testImplementation("com.squareup.okhttp3:mockwebserver:4.12.0")
    implementation("io.coil-kt:coil-compose:2.7.0")

    // PDF text layer, and on-device OCR for scanned pages and photos.
    implementation("com.tom-roush:pdfbox-android:2.0.27.0")
    implementation("com.google.mlkit:text-recognition:16.0.1")

    // pdfbox-android brings bouncycastle 1.72, which has published advisories; the API is compatible.
    constraints {
        implementation("org.bouncycastle:bcpkix-jdk15to18:1.87")
        implementation("org.bouncycastle:bcprov-jdk15to18:1.87")
        implementation("org.bouncycastle:bcutil-jdk15to18:1.87")
    }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
