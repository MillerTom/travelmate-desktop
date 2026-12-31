#!/bin/sh
# Build ucode in an MSYS2 "msys" shell and bundle it with a matching curl and getent, so that
# travelmate's plugins run unchanged on Windows.
# Needs: pacman -S gcc cmake make git pkgconf curl getent ca-certificates
set -eu
R=$(cd "$(dirname "$0")/.." && pwd); W=$R/.build; OUT=$R/src-tauri/resources/ucode
mkdir -p "$W"; cd "$W"
[ -d json-c ] || git clone -q --depth 1 --branch json-c-0.18-20240915 https://github.com/json-c/json-c.git
[ -d ucode ] || { git clone -q https://github.com/jow-/ucode.git; git -C ucode checkout -q c26214c683b6b1ff3d2b1ec1a37a4796b456d7db; }
# ucode knows no Cygwin/MSYS platform: its Linux branch fits. Modules are DLLs, which must link libucode.
sed -i 's/^#if defined(__linux__) || defined(__EMSCRIPTEN__)$/#if defined(__linux__) || defined(__EMSCRIPTEN__) || defined(__CYGWIN__)/' \
	ucode/include/ucode/internal/platform.h
grep -q '__CYGWIN__' ucode/include/ucode/internal/platform.h
grep -q '^target_link_libraries(fs_lib libucode)' ucode/CMakeLists.txt ||
	sed -i 's/^\( *\)target_link_options(fs_lib PRIVATE .*/&\n\1target_link_libraries(fs_lib libucode)/' ucode/CMakeLists.txt
# GCC on Windows warns about things upstream does not, and upstream builds with -Werror
sed -i 's/^\([[:space:]]*\)-Werror$/\1-Wno-char-subscripts/' ucode/CMakeLists.txt
# Windows libraries do not export weak symbols: make the module entry point a normal export
sed -i -e '/uc_module_init(.*__attribute__((weak));$/s/ __attribute__((weak))//' \
	-e 's/^void uc_module_entry(\(.*\)) __attribute__((weak));$/__declspec(dllexport) void uc_module_entry(\1);/' \
	ucode/include/ucode/module.h
grep -q 'dllexport' ucode/include/ucode/module.h
cmake -S json-c -B json-c-build -G "Unix Makefiles" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
	-DBUILD_TESTING=OFF -DBUILD_APPS=OFF -DCMAKE_INSTALL_PREFIX="$W/prefix" -DCMAKE_INSTALL_LIBDIR=lib >/dev/null
cmake --build json-c-build -j4 >/dev/null; cmake --install json-c-build >/dev/null
off=""
for m in UBUS UCI ULOOP RTNL NL80211 RESOLV SOCKET SERIAL ZLIB DIGEST FFI DEBUG IO LOG MATH NETADDR STRUCT; do off="$off -D${m}_SUPPORT=OFF"; done
# shellcheck disable=SC2086 # several flags on purpose
PKG_CONFIG_LIBDIR="$W/prefix/lib/pkgconfig" cmake -S ucode -B ucode-build -G "Unix Makefiles" $off \
	-DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$W/prefix" -DCMAKE_C_FLAGS="-D_GNU_SOURCE" >/dev/null
cmake --build ucode-build -j4 --target ucode fs_lib
rm -rf "$OUT"; mkdir -p "$OUT/etc"
find ucode-build -maxdepth 1 \( -name '*.exe' -o -name '*.dll' \) -exec cp {} "$OUT/" \;
# ucode takes only *.so for a native module, whatever the system calls them
mv "$OUT/fs.dll" "$OUT/fs.so"
cp /usr/bin/curl.exe /usr/bin/getent.exe "$OUT/"
# the MSYS2 libraries these need
for f in "$OUT"/*.exe "$OUT"/*.dll "$OUT"/*.so; do ldd "$f"; done | awk '$3 ~ /^\/usr\/bin\// { print $3 }' | sort -u |
	while read -r lib; do cp -n "$lib" "$OUT/" || true; done
cp /usr/ssl/certs/ca-bundle.crt "$OUT/etc/ca-bundle.crt"
ls -l "$OUT"
