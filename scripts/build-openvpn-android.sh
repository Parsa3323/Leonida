#!/usr/bin/env bash
# Builds OpenVPN for Android into the Android project's native libraries, as
# libovpnexec.so (the program) and libopenvpn.so (OpenVPN itself), from
# ics-openvpn's sources: OpenVPN 2 with the Android support Leonida's Kotlin
# side talks to. Needs git, the NDK (NDK_HOME) and CMake with Ninja, which
# it takes from the Android SDK (ANDROID_HOME) when that has them.
#
#   bash scripts/build-openvpn-android.sh
set -euo pipefail

COMMIT=406ca60e28a6a927064539c32f97a0b6839f8d3f
ABIS="arm64-v8a x86_64"
# Raised when scripts/quicken-openvpn.sh changes, so it's built again.
BUILT="$COMMIT quick1"

root="$(cd "$(dirname "$0")/.." && pwd)"
libs="$root/src-tauri/gen/android/app/src/main/jniLibs"
work="${TMPDIR:-/tmp}/leonida-openvpn"
ndk="${NDK_HOME:?Set NDK_HOME to the Android NDK}"
strip="$(ls -d "$ndk"/toolchains/llvm/prebuilt/*/bin | head -1)/llvm-strip"

# The SDK's own CMake 3, which comes with Ninja. A system CMake 4 refuses
# some of the older CMake files in these sources.
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -n "$sdk" ] && sdk_cmake="$(ls -d "$sdk"/cmake/3.*/bin 2>/dev/null | sort -V | tail -1)" && [ -n "$sdk_cmake" ]; then
  export PATH="$sdk_cmake:$PATH"
fi

done_already=true
for abi in $ABIS; do
  [ "$(cat "$libs/$abi/openvpn.version" 2>/dev/null)" = "$BUILT" ] || done_already=false
done
$done_already && exit 0

if [ ! -d "$work/src" ]; then
  git init -q "$work/src"
  git -C "$work/src" remote add origin https://github.com/schwabe/ics-openvpn.git
fi
git -C "$work/src" fetch -q --depth 1 origin "$COMMIT"
git -C "$work/src" checkout -q -f FETCH_HEAD
git -C "$work/src" submodule update -q --init --depth 1 main/src/main/cpp/openssl main/src/main/cpp/openvpn \
  main/src/main/cpp/lz4 main/src/main/cpp/fmt main/src/main/cpp/asio main/src/main/cpp/mbedtls main/src/main/cpp/openvpn3
git -C "$work/src/main/src/main/cpp/openvpn" checkout -q -f .
bash "$root/scripts/quicken-openvpn.sh" "$work/src/main/src/main/cpp/openvpn/src/openvpn"

for abi in $ABIS; do
  # ics-openvpn skips its OpenVPN 3 part, which needs SWIG, when the output
  # folder looks like one of its "skeleton" builds. Leonida only uses OpenVPN 2.
  build="$work/build/intermediates/cmake/skeleton/$abi"
  out="$build/build/intermediates/cmake/skeleton/release/obj/$abi"
  cmake -S "$work/src/main/src/main/cpp" -B "$build" -G Ninja \
    -DCMAKE_TOOLCHAIN_FILE="$ndk/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI="$abi" -DANDROID_PLATFORM=android-24 -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_LIBRARY_OUTPUT_DIRECTORY="$out/"
  cmake --build "$build" --target openvpn libovpnexec.so
  mkdir -p "$libs/$abi"
  "$strip" -o "$libs/$abi/libopenvpn.so" "$out/libopenvpn.so"
  "$strip" -o "$libs/$abi/libovpnexec.so" "$build/libovpnexec.so"
  printf %s "$BUILT" > "$libs/$abi/openvpn.version"
done
