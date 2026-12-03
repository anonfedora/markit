import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.markit.mobile"
    compileSdk = 37

    defaultConfig {
        minSdk = 28
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.9.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation(project(":tauri-android"))
    // GPL variant (needed for libx264/H.264 encoding, matching desktop's
    // ffmpeg output) of the actively-maintained community fork of the
    // retired arthenica/ffmpeg-kit — see docs/THIRD-PARTY-NOTICES.md for
    // the licensing note this carries (linked in-process, unlike
    // desktop's subprocess-spawned ffmpeg).
    implementation("dev.ffmpegkit-maintained:ffmpeg-kit-full-gpl:8.1.7")
    // ffmpeg-kit's own static init (FFmpegKitConfig.<clinit>) references
    // this directly but its Maven Central POM doesn't pull it in
    // transitively — confirmed on-device: every call crashed with
    // `NoClassDefFoundError: Lcom/arthenica/smartexception/java/Exceptions`
    // until this was added explicitly. A known, documented gotcha across
    // every ffmpeg-kit fork, not specific to this one. Note the package is
    // `smartexception.java`, NOT `.java9` — confirmed by dexdump that
    // `smart-exception-java9` ships a *different* class
    // (`smartexception.java9.Exceptions`) than the one `FFmpegKitConfig`
    // actually references; the "java9" artifact name refers to a Java
    // 9+ *language*-targeted build, unrelated to this package-name split.
    implementation("com.arthenica:smart-exception-java:0.2.1")
}
