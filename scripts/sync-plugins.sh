#!/bin/sh
# Vendor travelmate's login plugins and the libraries they use, pinned to one commit each.
# Only edit: travelmate's run directory comes from TRM_STATE.
# usage: sync-plugins.sh [upstream-commit] [meraki-commit]
set -eu
R=$(cd "$(dirname "$0")/.." && pwd)/src-tauri/resources
REF=${1:-9f96ceb}
MERAKI_REF=${2:-e3b728b8c5f803c8f1a92f7bf1137546f58ef012}
UP=https://raw.githubusercontent.com/openwrt/packages/$REF/net/travelmate
# meraki.uc is not merged upstream
MERAKI=https://raw.githubusercontent.com/blind-dev-azhasys/packages/$MERAKI_REF/net/travelmate
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
get() { curl -fsS -o "$T/raw" "$1" && sed "s|'/var/run/travelmate|getenv('TRM_STATE') + '|g" "$T/raw" > "$2"; }
mkdir "$T/plugins" "$T/lib"
for p in generic-click generic-user-pass telekom vodafone wifibahn; do get "$UP/files/login/$p.uc" "$T/plugins/$p.uc"; done
get "$MERAKI/files/login/meraki.uc" "$T/plugins/meraki.uc"
for l in common net form select uplink scan; do get "$UP/src/$l.uc" "$T/lib/$l.uc"; done
cp "$T"/plugins/*.uc "$R/plugins/"
cp "$T"/lib/*.uc "$R/lib/travelmate/"
printf 'openwrt/packages %s\nblind-dev-azhasys/packages %s (meraki.uc)\n' "$REF" "$MERAKI_REF" > "$R/plugins/SOURCE"
