$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } elseif ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $sdk 'ndk\27.2.12479018' }
$buildTools = Get-ChildItem -LiteralPath (Join-Path $sdk 'build-tools') -Directory | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
$platform = Get-ChildItem -LiteralPath (Join-Path $sdk 'platforms') -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'android.jar') } | Sort-Object { [version]($_.Name -replace '^android-', '') } -Descending | Select-Object -First 1
if (-not $buildTools -or -not $platform) { throw 'Android SDK build-tools or platform is missing.' }

$env:ANDROID_HOME = $sdk
$env:ANDROID_SDK_ROOT = $sdk
$env:ANDROID_NDK_HOME = $ndk
$env:JAVA_HOME = if ($env:JAVA_HOME) { $env:JAVA_HOME } else { 'C:\Program Files\Microsoft\jdk-21.0.13.103-hotspot' }
$ndkBin = Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$llvmBin = Join-Path $env:ProgramFiles 'LLVM\bin'
if (-not (Test-Path (Join-Path $llvmBin 'libclang.dll'))) { throw 'Install LLVM for Windows; bindgen needs libclang.dll.' }
$env:LIBCLANG_PATH = $llvmBin
$env:CLANG_PATH = Join-Path $ndkBin 'clang.exe'
$env:PATH = "$llvmBin;$ndkBin;$env:PATH"
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '8'

Push-Location $repo
try {
    $package = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the app version from Cargo.toml.' }
    $version = $package.packages | Where-Object { $_.name -eq 'z4-fm' } | Select-Object -First 1 -ExpandProperty version
    if (-not $version -or $version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "Invalid Z4 FM version: $version" }
    $versionName = $Matches[0]
    $versionCode = ([int]$Matches[1] * 1000000) + ([int]$Matches[2] * 1000) + [int]$Matches[3]
    cargo ndk -t arm64-v8a -P 26 -o android\app\src\main\jniLibs build --release --lib
    if ($LASTEXITCODE -ne 0) { throw 'Android Rust build failed.' }
    $jniLibs = Join-Path $repo 'android\app\src\main\jniLibs\arm64-v8a'
    $cppRuntime = Join-Path $ndk 'toolchains\llvm\prebuilt\windows-x86_64\sysroot\usr\lib\aarch64-linux-android\libc++_shared.so'
    Copy-Item -LiteralPath $cppRuntime -Destination (Join-Path $jniLibs 'libc++_shared.so') -Force

    $dist = Join-Path $repo 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $resources = Join-Path $dist 'z4-fm-android-resources.zip'
    $unsigned = Join-Path $dist 'z4-fm-android-unsigned.apk'
    $aligned = Join-Path $dist 'z4-fm-android-aligned.apk'
    $apk = Join-Path $dist 'z4-fm-android-arm64.apk'
    $aapt2 = Join-Path $buildTools.FullName 'aapt2.exe'
    $aapt = Join-Path $buildTools.FullName 'aapt.exe'
    $zipalign = Join-Path $buildTools.FullName 'zipalign.exe'
    $apksigner = Join-Path $buildTools.FullName 'apksigner.bat'

    & $aapt2 compile -o $resources --dir android\app\src\main\res
    if ($LASTEXITCODE -ne 0) { throw 'Android resources failed to compile.' }
    & $aapt2 link -o $unsigned --manifest android\AndroidManifest.xml -I (Join-Path $platform.FullName 'android.jar') -R $resources --auto-add-overlay --min-sdk-version 26 --target-sdk-version 35 --version-code $versionCode --version-name $versionName
    if ($LASTEXITCODE -ne 0) { throw 'Android manifest/resource linking failed.' }

    & jar uf $unsigned -C android\app\src\main\jniLibs arm64-v8a
    if ($LASTEXITCODE -ne 0) { throw 'Native libraries could not be added to the APK.' }
    & $zipalign -f -p 4 $unsigned $aligned
    if ($LASTEXITCODE -ne 0) { throw 'APK alignment failed.' }

    $keyDir = Join-Path $env:USERPROFILE '.android'
    New-Item -ItemType Directory -Force -Path $keyDir | Out-Null
    $key = Join-Path $keyDir 'debug.keystore'
    if (-not (Test-Path -LiteralPath $key)) {
        & keytool -genkeypair -keystore $key -storepass android -alias androiddebugkey -keypass android -dname 'CN=Android Debug,O=Android,C=US' -keyalg RSA -keysize 2048 -validity 10000
        if ($LASTEXITCODE -ne 0) { throw 'Android debug signing key could not be created.' }
    }
    & $apksigner sign --ks $key --ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android --out $apk $aligned
    if ($LASTEXITCODE -ne 0) { throw 'APK signing failed.' }
    & $apksigner verify --verbose $apk
    if ($LASTEXITCODE -ne 0) { throw 'APK signature verification failed.' }
    $idsig = "$apk.idsig"
    if (Test-Path -LiteralPath $idsig) { Remove-Item -LiteralPath $idsig -Force }
    & $zipalign -c -v 4 $apk
    if ($LASTEXITCODE -ne 0) { throw 'APK alignment verification failed.' }
    & $aapt dump badging $apk | Select-Object -First 8
    Get-Item -LiteralPath $apk | Select-Object FullName, Length

    Remove-Item -LiteralPath $resources, $unsigned, $aligned -Force
}
finally {
    Pop-Location
}
