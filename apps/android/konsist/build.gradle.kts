plugins {
    alias(libs.plugins.jvm.library.convention)
}

// Konsist architecture tests (docs/content/android/quality-tooling.md). The module has no production code: its tests
// parse the Kotlin sources of every other module, so they run without the Android SDK or the generated client.
dependencies {
    testImplementation(libs.konsist)
}

// Konsist reads files Gradle does not know about; declare them so `test` is never wrongly UP-TO-DATE or cached.
tasks.named<Test>("test") {
    inputs.files(
        rootProject.fileTree(rootDir) {
            include("**/src/**/*.kt")
            exclude("**/build/**", "konsist/**")
        },
    ).withPathSensitivity(PathSensitivity.RELATIVE).withPropertyName("kotlinSources")
}
