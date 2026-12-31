#!/bin/sh
# shellcheck disable=SC2016,SC2086 # literal $ORIGIN; $off is split into several flags on purpose
# Build a relocatable ucode (static json-c) into src-tauri/resources/ucode. Universal on macOS.
set -eu
R=$(cd "$(dirname "$0")/.." && pwd); W=${WORK:-$R/.build}; OUT=$R/src-tauri/resources/ucode
mkdir -p "$W"; cd "$W"
[ -d json-c ] || git clone -q --depth 1 --branch json-c-0.18-20240915 https://github.com/json-c/json-c.git
[ -d ucode ] || { git clone -q https://github.com/jow-/ucode.git; git -C ucode checkout -q c26214c683b6b1ff3d2b1ec1a37a4796b456d7db; }
if [ "$(uname)" = Darwin ]; then
	set -- -DCMAKE_OSX_ARCHITECTURES=x86_64\;arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=12.0; RP=@loader_path
else
	set --; RP='$ORIGIN'
fi
cmake -S json-c -B json-c-build "$@" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DBUILD_TESTING=OFF -DBUILD_APPS=OFF \
	-DCMAKE_POSITION_INDEPENDENT_CODE=ON -DCMAKE_INSTALL_PREFIX="$W/prefix" -DCMAKE_INSTALL_LIBDIR=lib >/dev/null
cmake --build json-c-build -j4 >/dev/null; cmake --install json-c-build >/dev/null
off=""
for m in UBUS UCI ULOOP RTNL NL80211 RESOLV SOCKET SERIAL ZLIB DIGEST FFI DEBUG IO LOG MATH NETADDR STRUCT; do off="$off -D${m}_SUPPORT=OFF"; done
PKG_CONFIG_LIBDIR="$W/prefix/lib/pkgconfig" cmake -S ucode -B ucode-build "$@" $off -DCMAKE_BUILD_TYPE=Release \
	-DCMAKE_PREFIX_PATH="$W/prefix" -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON -DCMAKE_INSTALL_RPATH="$RP" >/dev/null
cmake --build ucode-build -j4 >/dev/null
rm -rf "$OUT"; mkdir -p "$OUT"
cp ucode-build/ucode ucode-build/fs.so "$OUT/"
# upstream sets its own rpath, so point the binary at the library next to it
if [ "$(uname)" = Darwin ]; then
	cp ucode-build/libucode.0.dylib "$OUT/"
	install_name_tool -add_rpath @loader_path "$OUT/ucode"
	codesign --force -s - "$OUT/ucode"
else
	cp -L ucode-build/libucode.so.0 "$OUT/"
	patchelf --set-rpath '$ORIGIN' "$OUT/ucode" "$OUT/fs.so"
fi
# prove it runs without the build tree
mv "$W/ucode-build" "$W/ucode-build.off"
"$OUT/ucode" -L "$OUT/*.so" -e 'require("fs"); print("ucode ok\n")'; rc=$?
mv "$W/ucode-build.off" "$W/ucode-build"
exit $rc
