plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val syncSharedUi by tasks.registering(Copy::class) {
    from(rootProject.file("../ui"))
    from(rootProject.file("../assets/NextSAM-mark.png")) {
        rename { "logo.png" }
    }
    into(layout.projectDirectory.dir("src/main/assets/www"))
}

tasks.named("preBuild") {
    dependsOn(syncSharedUi)
}

android {
    namespace = "com.nextsam.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.nextsam.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 91
        versionName = "9.1.0"
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.webkit:webkit:1.12.1")
}
