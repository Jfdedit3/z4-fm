#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
: "${ANDROID_KEYSTORE_BASE64:?Android signing secrets are required}"
: "${ANDROID_STORE_PASSWORD:?Android signing secrets are required}"
: "${ANDROID_KEY_ALIAS:?Android signing secrets are required}"
: "${ANDROID_KEY_PASSWORD:?Android signing secrets are required}"

build_tools="$ANDROID_HOME/build-tools/35.0.0"
platform="$ANDROID_HOME/platforms/android-35/android.jar"
ndk="$ANDROID_HOME/ndk/27.2.12479018"
export ANDROID_NDK_HOME="$ndk"
cargo ndk -t arm64-v8a -P 26 -o android/app/src/main/jniLibs build --release --lib
cp "$ndk/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" \
  android/app/src/main/jniLibs/arm64-v8a/libc++_shared.so

# The version the release workflow builds, which is what the app says it is (Settings ›
# About, its build version): a nightly's is <version>-nightly.<date>, so the APK must be
# named that too, not Cargo.toml's 0.4.6 it leads up to. Without the workflow (run by
# hand), Cargo.toml's.
name=${YTM_VERSION:-$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | select(.name == "z4-fm") | .version')}
name=${name#v}
base=${name%%-nightly.*}
IFS=. read -r major minor patch <<< "$base"
# Android compares version codes to decide what installs over what: the release's is
# <major>.<minor>.<patch> times 10000, plus 9999 so it replaces the nightlies leading up
# to it; a nightly's adds twice the days since 2020 and its build number that day, so each
# one is newer than the last, across a new year too.
version_code=$(((major * 10000 + minor * 100 + patch) * 10000))
if [ "$name" = "$base" ]; then
  version_code=$((version_code + 9999))
else
  rest=${name#*-nightly.}
  day=${rest%%.*}
  build=1
  if [ "$rest" != "$day" ]; then build=${rest#*.}; fi
  days=$((($(date -u -d "${day:0:4}-${day:4:2}-${day:6:2}" +%s) - $(date -u -d 2020-01-01 +%s)) / 86400))
  version_code=$((version_code + days * 2 + build))
fi
echo "APK version $name (version code $version_code)"
mkdir -p dist
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The sign-in page is Java (an Activity with a WebView; the app is NativeActivity plus
# Rust): compile it and put it in the APK's classes.dex. There's no Gradle build here.
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
  javac_bin="$JAVA_HOME/bin/javac"
else
  javac_bin=javac
fi
mkdir -p "$tmp/classes" "$tmp/dex"
"$javac_bin" -source 8 -target 8 -Xlint:-options -classpath "$platform" -d "$tmp/classes" \
  android/app/src/main/java/app/z4fm/player/GoogleLogin.java \
  android/app/src/main/java/app/z4fm/player/GoogleLoginActivity.java
mapfile -t java_classes < <(find "$tmp/classes" -name '*.class')
"$build_tools/d8" --lib "$platform" --min-api 26 --output "$tmp/dex" "${java_classes[@]}"
"$build_tools/aapt2" compile -o "$tmp/resources.zip" --dir android/app/src/main/res
"$build_tools/aapt2" link -o "$tmp/unsigned.apk" --manifest android/AndroidManifest.xml \
  -I "$platform" -R "$tmp/resources.zip" --auto-add-overlay --min-sdk-version 26 \
  --target-sdk-version 35 --version-code "$version_code" --version-name "$name"
jar uf "$tmp/unsigned.apk" -C "$tmp/dex" classes.dex
mkdir -p "$tmp/native/lib/arm64-v8a"
cp android/app/src/main/jniLibs/arm64-v8a/*.so "$tmp/native/lib/arm64-v8a/"
# Android's loader requires lib/<abi>/..., not a top-level arm64-v8a/ directory.
jar uf "$tmp/unsigned.apk" -C "$tmp/native" lib/arm64-v8a
"$build_tools/zipalign" -f -p 4 "$tmp/unsigned.apk" "$tmp/aligned.apk"
printf '%s' "$ANDROID_KEYSTORE_BASE64" | base64 --decode > "$tmp/release.keystore"
"$build_tools/apksigner" sign --ks "$tmp/release.keystore" --ks-key-alias "$ANDROID_KEY_ALIAS" \
  --ks-pass "env:ANDROID_STORE_PASSWORD" --key-pass "env:ANDROID_KEY_PASSWORD" \
  --out dist/z4-fm-android-arm64.apk "$tmp/aligned.apk"
"$build_tools/apksigner" verify --verbose dist/z4-fm-android-arm64.apk
"$build_tools/zipalign" -c -v 4 dist/z4-fm-android-arm64.apk
entries=$(jar tf dist/z4-fm-android-arm64.apk)
grep -Fqx 'classes.dex' <<< "$entries"
grep -Fqx 'lib/arm64-v8a/libz4_fm.so' <<< "$entries"
grep -Fqx 'lib/arm64-v8a/libc++_shared.so' <<< "$entries"
"$build_tools/aapt" dump badging dist/z4-fm-android-arm64.apk | head -n 8
