#!/usr/bin/env bash
# Builds OpenVPN for macOS, for Apple silicon and Intel in one file, into
# src-tauri/binaries/openvpn-universal-apple-darwin, with OpenSSL built in,
# so a Mac needs nothing else installed. It takes the newest OpenVPN 2 and
# OpenSSL releases from GitHub each time, so every Leonida release carries
# the latest. Needs Xcode's command line tools and curl.
#
#   bash scripts/build-openvpn-macos.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/src-tauri/binaries/openvpn-universal-apple-darwin"
# Tauri builds each half of the universal app on its own, and each needs
# its own copy.
arm="$root/src-tauri/binaries/openvpn-aarch64-apple-darwin"
intel="$root/src-tauri/binaries/openvpn-x86_64-apple-darwin"
work="${TMPDIR:-/tmp}/leonida-openvpn-macos"
jobs="$(sysctl -n hw.ncpu)"
min=11.0

# GITHUB_TOKEN, when there is one, keeps GitHub's API from limiting us.
api() {
  curl -fsSL ${GITHUB_TOKEN:+-H "Authorization: Bearer $GITHUB_TOKEN"} "https://api.github.com/repos/$1"
}
# The newest release whose tag matches, skipping alphas, betas and release candidates.
latest() {
  api "$1/releases?per_page=30" \
    | grep -o '"tag_name": *"[^"]*"' | sed 's/.*"\([^"]*\)"$/\1/' \
    | grep -E "$2" | grep -viE 'alpha|beta|rc|pre' | sort -V | tail -1
}

openvpn_tag="$(latest OpenVPN/openvpn '^v2\.[0-9]+\.[0-9]+$')"
openssl_tag="$(latest openssl/openssl '^openssl-[0-9]+\.[0-9]+\.[0-9]+$')"
[ -n "$openvpn_tag" ] && [ -n "$openssl_tag" ] || { echo "Couldn't find the newest OpenVPN and OpenSSL" >&2; exit 1; }
openvpn="openvpn-${openvpn_tag#v}"
openssl="$openssl_tag"
echo "Building $openvpn with $openssl"

[ "$(cat "$out.version" 2>/dev/null)" = "$openvpn $openssl" ] && [ -x "$out" ] && [ -x "$arm" ] && [ -x "$intel" ] && exit 0

# Nothing half-built is left for the app to pick up if this fails.
rm -f "$out" "$out.version" "$arm" "$intel"
rm -rf "$work"
mkdir -p "$work"
cd "$work"
curl -fsSL -o openvpn.tar.gz "https://github.com/OpenVPN/openvpn/releases/download/$openvpn_tag/$openvpn.tar.gz"
curl -fsSL -o openssl.tar.gz "https://github.com/openssl/openssl/releases/download/$openssl_tag/$openssl.tar.gz"
# OpenSSL publishes each file's SHA-256 next to it.
curl -fsSL -o openssl.tar.gz.sha256 "https://github.com/openssl/openssl/releases/download/$openssl_tag/$openssl.tar.gz.sha256"
[ "$(shasum -a 256 openssl.tar.gz | cut -d' ' -f1)" = "$(grep -oE '[0-9a-f]{64}' openssl.tar.gz.sha256 | head -1)" ] \
  || { echo "The OpenSSL download doesn't match its checksum" >&2; exit 1; }

for arch in arm64 x86_64; do
  if [ "$arch" = arm64 ]; then ssl_target=darwin64-arm64-cc; host=aarch64-apple-darwin; else ssl_target=darwin64-x86_64-cc; host=x86_64-apple-darwin; fi
  prefix="$work/prefix-$arch"
  mkdir -p "ssl-$arch" "vpn-$arch"
  tar -xzf openssl.tar.gz -C "ssl-$arch" --strip-components 1
  tar -xzf openvpn.tar.gz -C "vpn-$arch" --strip-components 1
  # A newer OpenVPN it doesn't fit still works, only slower to connect.
  bash "$root/scripts/quicken-openvpn.sh" "vpn-$arch/src/openvpn" || echo "Building OpenVPN as it is" >&2

  (cd "ssl-$arch" \
    && ./Configure "$ssl_target" no-shared no-tests no-docs no-apps --prefix="$prefix" --libdir=lib -mmacosx-version-min=$min \
    && make -j"$jobs" >/dev/null \
    && make install_sw >/dev/null)

  # macOS has utun built in, so OpenVPN needs no driver. Compression and
  # plugins are left out: Leonida's profiles don't use them.
  (cd "vpn-$arch" \
    && ./configure --host="$host" --enable-static --disable-shared \
         --disable-lzo --disable-lz4 --disable-plugins --disable-plugin-auth-pam --disable-plugin-down-root \
         --disable-pkcs11 --disable-debug \
         CC="clang -arch $arch -mmacosx-version-min=$min" \
         OPENSSL_CFLAGS="-I$prefix/include" \
         OPENSSL_LIBS="$prefix/lib/libssl.a $prefix/lib/libcrypto.a" \
         >/dev/null \
    && make -j"$jobs" >/dev/null)
done

# It mustn't need anything from Homebrew or elsewhere on the Mac that built
# it. otool names each binary on a line ending in a colon, then its libraries.
for bin in vpn-arm64/src/openvpn/openvpn vpn-x86_64/src/openvpn/openvpn; do
  strip -x "$bin"
  if otool -L "$bin" | grep -vE ':$' | grep -vE '^\s*/(usr/lib|System)/'; then
    echo "OpenVPN links to libraries a Mac doesn't have" >&2
    exit 1
  fi
done
mkdir -p "$(dirname "$out")"
cp vpn-arm64/src/openvpn/openvpn "$arm"
cp vpn-x86_64/src/openvpn/openvpn "$intel"
lipo -create "$arm" "$intel" -output "$out"
chmod +x "$out" "$arm" "$intel"
printf '%s %s' "$openvpn" "$openssl" > "$out.version"
"$out" --version | head -1 || true
