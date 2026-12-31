#!/bin/sh
# Build ucode in an MSYS2 "msys" shell and bundle it with a matching curl and getent, so that
# travelmate's plugins run unchanged on Windows.
# Needs: pacman -S gcc cmake make git pkgconf curl getent ca-certificates
set -eu
R=$(cd "$(dirname "$0")/.." && pwd); W=$R/.build; OUT=$R/src-tauri/resources/ucode
mkdir -p "$W"; cd "$W"
[ -d json-c ] || git clone -q --depth 1 --branch json-c-0.18-20240915 https://github.com/json-c/json-c.git
[ -d ucode ] || { git clone -q https://github.com/jow-/ucode.git; git -C ucode checkout -q c26214c683b6b1ff3d2b1ec1a37a4796b456d7db; }
cmake -S json-c -B json-c-build -G "Unix Makefiles" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
	-DBUILD_TESTING=OFF -DBUILD_APPS=OFF -DCMAKE_INSTALL_PREFIX="$W/prefix" -DCMAKE_INSTALL_LIBDIR=lib >/dev/null
cmake --build json-c-build -j4 >/dev/null; cmake --install json-c-build >/dev/null
off=""
for m in UBUS UCI ULOOP RTNL NL80211 RESOLV SOCKET SERIAL ZLIB DIGEST FFI DEBUG IO LOG MATH NETADDR STRUCT; do off="$off -D${m}_SUPPORT=OFF"; done
# shellcheck disable=SC2086 # several flags on purpose
PKG_CONFIG_LIBDIR="$W/prefix/lib/pkgconfig" cmake -S ucode -B ucode-build -G "Unix Makefiles" $off \
	-DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$W/prefix" >/dev/null
cmake --build ucode-build -j4
rm -rf "$OUT"; mkdir -p "$OUT/etc"
find ucode-build -maxdepth 1 \( -name '*.exe' -o -name '*.dll' \) -exec cp {} "$OUT/" \;
rm -f "$OUT/utpl.exe" "$OUT/ucc.exe" "$OUT/udbg.exe"
cp /usr/bin/curl.exe /usr/bin/getent.exe "$OUT/"
# the MSYS2 libraries these need
for f in "$OUT"/*.exe "$OUT"/*.dll; do ldd "$f"; done | awk '$3 ~ /^\/usr\/bin\// { print $3 }' | sort -u |
	while read -r lib; do cp -n "$lib" "$OUT/" || true; done
cp /usr/ssl/certs/ca-bundle.crt "$OUT/etc/ca-bundle.crt"
ls -l "$OUT"
