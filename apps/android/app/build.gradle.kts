import com.google.protobuf.gradle.id

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.protobuf)
}

val repo = rootProject.layout.projectDirectory.dir("../..")
val i18nAssets = layout.buildDirectory.dir("generated/i18n/assets")
val paletteKotlin = layout.buildDirectory.dir("generated/palettes/kotlin")

/** Kopuz has one version: the root workspace's. */
val kopuzVersion: String = providers.fileContents(repo.file("Cargo.toml")).asText.get().lines()
    .dropWhile { it.trim() != "[workspace.package]" }
    .firstNotNullOf { Regex("""^version = "(.+)"$""").find(it.trim())?.groupValues?.get(1) }
val nightly = "-nightly." in kopuzVersion

/**
 * The versionCode the legacy app packed (major*10000 + minor*100 + patch, a pre-release of x.y.0 one
 * below it), so a release updates an existing install; a nightly is its date and run (202612062).
 */
val kopuzVersionCode: Int = if (nightly) {
    val (date, run) = Regex("""-nightly\.(\d{8})(?:\.(\d))?$""").find(kopuzVersion)!!.destructured
    date.toInt() * 10 + (run.toIntOrNull() ?: 0)
} else {
    val (major, minor, patch) = kopuzVersion.substringBefore('-').split('.').map(String::toInt)
    major * 10000 + minor * 100 + patch - if ('-' in kopuzVersion) 1 else 0
}

android {
    // The player's shared Kotlin refers to `R` unqualified from package moe.kopuz.kopuz.
    namespace = "moe.kopuz.kopuz"
    compileSdk = 37
    compileSdkMinor = 1
    ndkVersion = "26.3.11579264"

    defaultConfig {
        applicationId = if (nightly) "moe.kopuz.kopuz.nightly" else "moe.kopuz.kopuz"
        minSdk = 31
        targetSdk = 35
        versionCode = kopuzVersionCode
        versionName = kopuzVersion
        resValue("string", "app_name", if (nightly) "Kopuz Nightly" else "Kopuz")
        ndk { abiFilters += "arm64-v8a" }
    }

    signingConfigs {
        System.getenv("KOPUZ_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }?.let { keystore ->
            create("kopuz") {
                storeFile = file(keystore)
                storePassword = System.getenv("KOPUZ_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KOPUZ_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("KOPUZ_ANDROID_KEY_PASSWORD")?.takeIf { it.isNotBlank() } ?: System.getenv("KOPUZ_ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }

    flavorDimensions += "distribution"
    productFlavors {
        create("standard") {
            dimension = "distribution"
            signingConfig = signingConfigs.findByName("kopuz") ?: signingConfigs.getByName("debug")
        }
        create("fdroid") {
            dimension = "distribution"
        }
    }

    dependenciesInfo {
        includeInApk = false
    }

    buildFeatures {
        compose = true
        resValues = true
    }

    sourceSets {
        getByName("main") {
            kotlin.srcDir(repo.dir("daemon/player/android-src/java").asFile)
            kotlin.srcDir(paletteKotlin.get().asFile)
            assets.srcDir(i18nAssets.get().asFile)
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

/** Kopuz's Fluent translations, resolved at runtime by `I18n`. */
val copyTranslations by tasks.registering(Sync::class) {
    from(repo.dir("apps/common/i18n/locales")) { include("*.ftl") }
    into(i18nAssets.map { it.dir("i18n") })
}

/** The desktop app's built-in themes, read from its Rust source so both apps offer the same ones. */
val generatePalettes by tasks.registering {
    val source = repo.file("apps/kopuz/crates/theme/src/palettes.rs")
    val out = paletteKotlin
    inputs.file(source)
    outputs.dir(out)
    doLast {
        val text = source.asFile.readText().substringBefore("#[cfg(test)]")
        val field = Regex("""(\w+): (?:"([^"]*)"|(true|false))""")
        val keys = listOf(
            "bg", "raised", "surface", "text", "text_muted", "accent", "accent_soft", "accent_alt",
            "accent_deep", "highlight", "highlight_dark", "progress", "danger",
        )
        val entries = text.split("Palette {").drop(1).map { block ->
            val values = field.findAll(block.substringBefore("}")).associate { it.groupValues[1] to (it.groupValues[2].ifEmpty { it.groupValues[3] }) }
            val colors = keys.joinToString(", ") { "0xFF" + values.getValue(it).removePrefix("#").uppercase() }
            "    KopuzPalette(\"${values.getValue("name")}\", ${values.getValue("dark")}, $colors),"
        }
        val file = out.get().file("moe/kopuz/kopuz/compose/ui/BuiltInPalettes.kt").asFile
        file.parentFile.mkdirs()
        file.writeText(
            "package moe.kopuz.kopuz.compose.ui\n\n" +
                "/** Generated from apps/kopuz/crates/theme/src/palettes.rs. */\n" +
                "internal val BUILT_IN_PALETTES: List<KopuzPalette> = listOf(\n" +
                entries.joinToString("\n") + "\n)\n",
        )
    }
}

/** The daemon core, cross-compiled by cargo outside Gradle's toolchain. */
for (flavor in listOf("standard", "fdroid")) {
    val jni = layout.buildDirectory.dir("rust/$flavor/jniLibs")
    val core = tasks.register<Exec>("build${flavor.replaceFirstChar { it.uppercase() }}RustCore") {
        environment("KOPUZ_FDROID", if (flavor == "fdroid") "1" else "0")
        commandLine(rootProject.file("scripts/build-core.sh").absolutePath, jni.get().asFile.absolutePath)
        outputs.dir(jni)
        outputs.upToDateWhen { false }
    }
    android.sourceSets.getByName(flavor).jniLibs.srcDir(jni.get().asFile)
    androidComponents.onVariants(androidComponents.selector().withFlavor("distribution" to flavor)) {
        it.lifecycleTasks.registerPreBuild(core)
    }
}

tasks.named("preBuild") { dependsOn(copyTranslations, generatePalettes) }

dependencies {
    val bom = platform(libs.compose.bom)
    implementation(bom)
    implementation(libs.compose.material3)
    implementation(libs.material.kolor)
    implementation(libs.reorderable)
    implementation(libs.exoplayer)
    "standardImplementation"(libs.translate)
    "standardImplementation"(libs.language.id)
    "standardImplementation"(libs.tasks)
    testImplementation(libs.junit)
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
    implementation(libs.javascriptengine)
}
