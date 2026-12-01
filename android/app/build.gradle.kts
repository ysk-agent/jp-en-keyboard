plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Build-time Gemini key embedding (obfuscation only).
//
// Gradle reads GEMINI_API_KEY from the environment (CI passes the
// GitHub Secret of the same name) and generates EmbeddedKey.kt with
// the key XOR-obfuscated against a fixed mask derived from the
// application id. This is OBFUSCATION, NOT ENCRYPTION: anyone with
// the APK can recover the key. It only keeps the key out of the
// source tree and out of BuildConfig's plain strings. When the env
// var is absent the generated key is empty and the IME falls back to
// the local (non-cloud) decider. The generated file lives under
// build/ and is never committed.
val generateEmbeddedKey by tasks.registering {
    val outFile = layout.buildDirectory.file(
        "generated/source/embeddedkey/main/dev/moriya/ime/android/EmbeddedKey.kt"
    )
    outputs.file(outFile)
    doLast {
        val key = System.getenv("GEMINI_API_KEY") ?: ""
        val mask = "dev.moriya.ime.android".toByteArray(Charsets.UTF_8)
        val enc = key.toByteArray(Charsets.UTF_8).mapIndexed { i, b ->
            (b.toInt() xor mask[i % mask.size].toInt())
        }
        val f = outFile.get().asFile
        f.parentFile.mkdirs()
        f.writeText(
            """
            package dev.moriya.ime.android

            // GENERATED at build time from the GEMINI_API_KEY environment
            // variable. XOR-obfuscated with a fixed mask: obfuscation only,
            // NOT encryption. Do not treat this as protecting the key.
            object EmbeddedKey {
                private val ENCODED = intArrayOf(${enc.joinToString(", ")})
                private val MASK = "dev.moriya.ime.android".toByteArray(Charsets.UTF_8)

                fun geminiKey(): String {
                    val bytes = ByteArray(ENCODED.size) { i ->
                        (ENCODED[i] xor MASK[i % MASK.size].toInt()).toByte()
                    }
                    return String(bytes, Charsets.UTF_8)
                }
            }
            """.trimIndent() + "\n"
        )
    }
}

android {
    namespace = "dev.moriya.ime.android"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.moriya.ime.android"
        minSdk = 26
        targetSdk = 34
        versionCode = 1
        versionName = "0.0.1"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            java.srcDir(layout.buildDirectory.dir("generated/source/embeddedkey/main"))
        }
    }
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
    dependsOn(generateEmbeddedKey)
}

dependencies {
    // UniFFI's generated Kotlin bindings ride on JNA.
    implementation("net.java.dev.jna:jna:5.14.0@aar")
}
