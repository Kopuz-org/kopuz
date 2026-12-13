pluginManagement {
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2")
        mavenCentral()
    }
    resolutionStrategy.eachPlugin {
        if (requested.id.id == "com.google.protobuf" && requested.version != null) {
            useModule("com.google.protobuf:protobuf-gradle-plugin:${requested.version}")
        }
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2")
        mavenCentral()
    }
}

rootProject.name = "kopuz-android"
include(":app")
