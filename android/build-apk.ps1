$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } elseif ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $sdk 'ndk\27.2.12479018' }
$androidAbi = if ($env:Z4_ANDROID_ABI) { $env:Z4_ANDROID_ABI } else { 'arm64-v8a' }
$androidTriple = switch ($androidAbi) {
    'arm64-v8a' { 'aarch64-linux-android' }
    'x86_64' { 'x86_64-linux-android' }
    default { throw "Unsupported Android ABI: $androidAbi (use arm64-v8a or x86_64)." }
}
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
    # As android/build-apk.sh: a nightly's YTM_VERSION, else Cargo.toml's.
    $version = $env:YTM_VERSION
    if (-not $version) {
        $package = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0) { throw 'Could not read the app version from Cargo.toml.' }
        $version = $package.packages | Where-Object { $_.name -eq 'z4-fm' } | Select-Object -First 1 -ExpandProperty version
    }
    if (-not $version -or -not ($version -match '^(?<major>\d+)\.(?<minor>\d+)\.(?<patch>\d+)(?:-nightly\.(?<day>\d{8})(?:\.(?<build>\d+))?)?$')) { throw "Invalid Z4 FM version: $version" }
    $versionName = $version
    # The release's code ends in 9999, so it replaces the nightlies leading up to it; a
    # nightly's adds twice the days since 2020 and its build number that day, so each one
    # is newer than the last, across a new year too.
    $versionCode = (([int]$Matches['major'] * 10000) + ([int]$Matches['minor'] * 100) + [int]$Matches['patch']) * 10000
    if ($Matches['day']) {
        $day = [datetime]::ParseExact($Matches['day'], 'yyyyMMdd', [Globalization.CultureInfo]::InvariantCulture)
        $days = [int]($day - [datetime]::new(2020, 1, 1)).TotalDays
        $build = if ($Matches['build']) { [int]$Matches['build'] } else { 1 }
        $versionCode += $days * 2 + $build
    } else {
        $versionCode += 9999
    }
    # ARM64 is the distributable build. x86_64 is available for local emulator checks.
    cargo ndk -t $androidAbi -P 26 -o android\app\src\main\jniLibs build --release --lib
    if ($LASTEXITCODE -ne 0) { throw 'Android Rust build failed.' }
    $jniLibs = Join-Path (Join-Path $repo 'android\app\src\main\jniLibs') $androidAbi
    $cppRuntime = Join-Path $ndk "toolchains\llvm\prebuilt\windows-x86_64\sysroot\usr\lib\$androidTriple\libc++_shared.so"
    Copy-Item -LiteralPath $cppRuntime -Destination (Join-Path $jniLibs 'libc++_shared.so') -Force

    $dist = Join-Path $repo 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $resources = Join-Path $dist 'z4-fm-android-resources.zip'
    $unsigned = Join-Path $dist 'z4-fm-android-unsigned.apk'
    $aligned = Join-Path $dist 'z4-fm-android-aligned.apk'
    $apk = Join-Path $dist "z4-fm-android-$androidAbi.apk"
    $aapt2 = Join-Path $buildTools.FullName 'aapt2.exe'
    $aapt = Join-Path $buildTools.FullName 'aapt.exe'
    $zipalign = Join-Path $buildTools.FullName 'zipalign.exe'
    $apksigner = Join-Path $buildTools.FullName 'apksigner.bat'
    $d8 = Join-Path $buildTools.FullName 'd8.bat'
    $javac = Join-Path $env:JAVA_HOME 'bin\javac.exe'

    # The sign-in page is Java (an Activity with a WebView): compile it, and dex it into
    # the APK, as android/build-apk.sh does.
    $classes = Join-Path $dist 'z4-fm-android-classes'
    $dex = Join-Path $dist 'z4-fm-android-dex'
    New-Item -ItemType Directory -Force -Path $classes, $dex | Out-Null
    & $javac -source 8 -target 8 -Xlint:-options -classpath (Join-Path $platform.FullName 'android.jar') -d $classes `
        (Join-Path $repo 'android\app\src\main\java\app\z4fm\player\GoogleLogin.java') `
        (Join-Path $repo 'android\app\src\main\java\app\z4fm\player\GoogleLoginActivity.java')
    if ($LASTEXITCODE -ne 0) { throw 'The sign-in page failed to compile.' }
    $classFiles = Get-ChildItem -LiteralPath $classes -Recurse -Filter *.class | ForEach-Object { $_.FullName }
    & $d8 --lib (Join-Path $platform.FullName 'android.jar') --min-api 26 --output $dex $classFiles
    if ($LASTEXITCODE -ne 0) { throw 'The sign-in page could not be dexed.' }

    & $aapt2 compile -o $resources --dir android\app\src\main\res
    if ($LASTEXITCODE -ne 0) { throw 'Android resources failed to compile.' }
    & $aapt2 link -o $unsigned --manifest android\AndroidManifest.xml -I (Join-Path $platform.FullName 'android.jar') -R $resources --auto-add-overlay --min-sdk-version 26 --target-sdk-version 35 --version-code $versionCode --version-name $versionName
    if ($LASTEXITCODE -ne 0) { throw 'Android manifest/resource linking failed.' }
    & jar uf $unsigned -C $dex classes.dex
    if ($LASTEXITCODE -ne 0) { throw 'The sign-in page could not be added to the APK.' }

    # Android's loader requires lib/<abi>/..., not a top-level <abi>/ directory.
    $nativeStage = Join-Path ([System.IO.Path]::GetTempPath()) "z4fm-android-native-$PID"
    $nativeAbiDir = Join-Path $nativeStage "lib\$androidAbi"
    New-Item -ItemType Directory -Force -Path $nativeAbiDir | Out-Null
    Copy-Item -Path (Join-Path $jniLibs '*.so') -Destination $nativeAbiDir -Force
    & jar uf $unsigned -C $nativeStage "lib\$androidAbi"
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
    $apkEntries = & jar tf $apk
    if ($LASTEXITCODE -ne 0 -or $apkEntries -notcontains "lib/$androidAbi/libz4_fm.so" -or $apkEntries -notcontains "lib/$androidAbi/libc++_shared.so") {
        throw "APK is missing native libraries under lib/$androidAbi/."
    }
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
    if ($nativeStage -and (Test-Path -LiteralPath $nativeStage)) {
        Remove-Item -LiteralPath $nativeStage -Recurse -Force
    }
    Pop-Location
}
