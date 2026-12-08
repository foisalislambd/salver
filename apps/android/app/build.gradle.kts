plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "dev.salver.app"
    compileSdk = 34

    val salverVersion = rootProject.file("../../VERSION.md").readLines()
        .first { it.isNotBlank() && !it.trimStart().startsWith("<!") }
        .trim()
    val salverParts = salverVersion.split(".")
    defaultConfig {
        applicationId = "dev.salver.app"
        minSdk = 26
        targetSdk = 34
        versionCode = salverParts[0].toInt() * 10000 + salverParts[1].toInt() * 100 + salverParts[2].toInt()
        versionName = salverVersion
    }

    buildTypes {
        release {
            isMinifyEnabled = false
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
    lint {
        abortOnError = true
        // AndroidX versions newer than the ones below require compileSdk 35.
        disable += "GradleDependency"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    // On-device OCR for the core's OCR perception channel (bundled model).
    implementation("com.google.mlkit:text-recognition:16.0.1")
}
