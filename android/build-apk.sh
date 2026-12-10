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

version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | select(.name == "z4-fm") | .version')
version=${version%%-*}
IFS=. read -r major minor patch <<< "$version"
version_code=$((major * 1000000 + minor * 1000 + patch))
mkdir -p dist
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$build_tools/aapt2" compile -o "$tmp/resources.zip" --dir android/app/src/main/res
"$build_tools/aapt2" link -o "$tmp/unsigned.apk" --manifest android/AndroidManifest.xml \
  -I "$platform" -R "$tmp/resources.zip" --auto-add-overlay --min-sdk-version 26 \
  --target-sdk-version 35 --version-code "$version_code" --version-name "$version"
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
grep -Fqx 'lib/arm64-v8a/libz4_fm.so' <<< "$entries"
grep -Fqx 'lib/arm64-v8a/libc++_shared.so' <<< "$entries"
"$build_tools/aapt" dump badging dist/z4-fm-android-arm64.apk | head -n 8
