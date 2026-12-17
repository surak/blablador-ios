plugins {
    // The Android plugin compiles Kotlin itself (Kotlin 2.5); the Compose and serialization plugins must match it.
    id("com.android.application") version "9.5.3" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.5.0" apply false
    id("org.jetbrains.kotlin.plugin.serialization") version "2.5.0" apply false
}
