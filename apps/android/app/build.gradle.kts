import com.google.protobuf.gradle.id

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.protobuf)
}

val repo = rootProject.layout.projectDirectory.dir("../..")
val rustJniLibs = layout.buildDirectory.dir("rust/jniLibs")
val vendoredKotlin = layout.buildDirectory.dir("generated/vendored/kotlin")

android {
    // The player's shared Kotlin refers to `R` unqualified from package moe.kopuz.kopuz.
    namespace = "moe.kopuz.kopuz"
    compileSdk = 37
    compileSdkMinor = 1
    ndkVersion = "26.3.11579264"

    defaultConfig {
        applicationId = "moe.kopuz.kopuz.compose"
        minSdk = 31
        targetSdk = 35
        versionCode = 1
        versionName = "0.0.0"
        ndk { abiFilters += "arm64-v8a" }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    buildFeatures { compose = true }

    sourceSets {
        getByName("main") {
            kotlin.srcDir(repo.dir("daemon/player/android-src/java").asFile)
            kotlin.srcDir(vendoredKotlin.get().asFile)
            res.srcDir(repo.dir("apps/kopuz/mobile/android/kopuz-app/res").asFile)
            jniLibs.srcDir(rustJniLibs.get().asFile)
        }
    }

    packaging { jniLibs { useLegacyPackaging = false } }
}

protobuf {
    protoc { artifact = "com.google.protobuf:protoc:${libs.versions.protobuf.get()}" }
    plugins {
        id("grpc") { artifact = "io.grpc:protoc-gen-grpc-java:${libs.versions.grpc.get()}" }
        id("grpckt") { artifact = "io.grpc:protoc-gen-grpc-kotlin:${libs.versions.grpcKotlin.get()}:jdk8@jar" }
    }
    generateProtoTasks {
        all().forEach { task ->
            task.builtins {
                create("java") { option("lite") }
                create("kotlin") { option("lite") }
            }
            task.plugins {
                create("grpc") { option("lite") }
                create("grpckt") { option("lite") }
            }
        }
    }
}

/** rustls-platform-verifier's Kotlin half, which the GPUI app vendors beside its own activity stand-in. */
val vendorRustlsKotlin by tasks.registering(Sync::class) {
    from(repo.dir("apps/kopuz/mobile/android/kopuz-app/kotlin")) { include("org/rustls/**") }
    into(vendoredKotlin)
}

/** The daemon core, cross-compiled by cargo outside Gradle's toolchain. */
val buildRustCore by tasks.registering(Exec::class) {
    commandLine(rootProject.file("scripts/build-core.sh").absolutePath, rustJniLibs.get().asFile.absolutePath)
    outputs.dir(rustJniLibs)
    outputs.upToDateWhen { false }
}

tasks.named("preBuild") { dependsOn(vendorRustlsKotlin, buildRustCore) }

dependencies {
    val bom = platform(libs.compose.bom)
    implementation(bom)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons)
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    debugImplementation(libs.compose.ui.tooling)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.coroutines.android)
    implementation(libs.protobuf.kotlin.lite)
    implementation(libs.grpc.okhttp)
    implementation(libs.grpc.android)
    implementation(libs.grpc.protobuf.lite)
    implementation(libs.grpc.stub)
    implementation(libs.grpc.kotlin.stub)
}
