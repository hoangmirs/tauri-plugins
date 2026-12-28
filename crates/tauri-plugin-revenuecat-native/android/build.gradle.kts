import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
  id("com.android.library")
  id("org.jetbrains.kotlin.android")
}

android {
  namespace = "dev.hoangmirs.revenuecat"
  compileSdk = 36

  defaultConfig {
    minSdk = 24
  }

  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
}

kotlin {
  compilerOptions {
    jvmTarget = JvmTarget.JVM_17
  }
}

dependencies {
  implementation(project(":tauri-android"))
  implementation("androidx.appcompat:appcompat:1.7.1")
  // The same version as `ios/Package.swift`.
  val hybridCommon = "22.3.0"
  implementation("com.revenuecat.purchases:purchases-hybrid-common:$hybridCommon")
  implementation("com.revenuecat.purchases:purchases-hybrid-common-ui:$hybridCommon")
  implementation("com.revenuecat.purchases:purchases-hybrid-common-store-amazon:$hybridCommon")
}
