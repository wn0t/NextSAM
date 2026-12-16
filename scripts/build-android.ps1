$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "C:\Android\Sdk" }
$Ndk = (Get-ChildItem "$Sdk\ndk" -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1).FullName
$Jdk = if ($env:JAVA_HOME) { $env:JAVA_HOME } else { (Get-ChildItem "C:\Program Files\Microsoft\jdk-17*" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1).FullName }

if (-not $Ndk) { throw "Android NDK não encontrado em $Sdk\ndk." }
if (-not $Jdk) { throw "JDK 17 não encontrado." }

$env:ANDROID_HOME = $Sdk
$env:ANDROID_SDK_ROOT = $Sdk
$env:ANDROID_NDK_HOME = $Ndk
$env:JAVA_HOME = $Jdk
$env:PATH = "$Jdk\bin;$env:USERPROFILE\.cargo\bin;$Sdk\platform-tools;$env:PATH"

Push-Location $Root
try {
    Write-Host "==> 1/3 Compilando biblioteca nativa Rust (arm64-v8a + armeabi-v7a)..." -ForegroundColor Cyan
    $env:RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384"
    cargo ndk -t arm64-v8a -t armeabi-v7a -o android\app\src\main\jniLibs build -p nextsam-android --release
    if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar libnextsam_android.so com cargo-ndk." }

    Write-Host "==> 2/3 Compilando APK Android (Gradle assembleRelease)..." -ForegroundColor Cyan
    Push-Location "$Root\android"
    try {
        "sdk.dir=$($Sdk.Replace('\', '\\'))" | Set-Content -Path "local.properties" -Encoding ASCII
        & .\gradlew.bat assembleRelease --no-daemon
        if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar APK com Gradle." }
    } finally {
        Pop-Location
    }

    Write-Host "==> 3/3 Copiando NextSAM.apk para release\NextSAM.apk..." -ForegroundColor Cyan
    New-Item -ItemType Directory -Force "$Root\release" | Out-Null
    $ApkSrc = "$Root\android\app\build\outputs\apk\release\app-release.apk"
    Copy-Item $ApkSrc "$Root\release\NextSAM.apk" -Force
    Write-Host "Pronto! APK gerado em: $Root\release\NextSAM.apk" -ForegroundColor Green
} finally {
    Pop-Location
}
