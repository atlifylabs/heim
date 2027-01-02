pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "heim-manager"
include(":app")

val localAtlifyAndroid = file("../../../android")
if (localAtlifyAndroid.exists()) {
    includeBuild(localAtlifyAndroid)
}
